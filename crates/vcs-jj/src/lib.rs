//! `Repository` for jj, through jj-lib. It reads at the head operation, and writes only the
//! working-copy snapshots of `resolve` (spec §7.4). The jj-native API also rewrites commits
//! (spec §7.5). Concurrent operations merge as each jj command merges them.

mod absorb;
pub mod config;
mod converge;
mod describe;
mod evolog;
mod history;
mod interdiff;
mod listing;
mod native;
mod parts;
mod prefix;
mod split;
#[cfg(feature = "testing")]
pub mod testing;
pub mod tool_config;
mod undo;

pub use absorb::{
    AbsorbHunk, AbsorbRequest, Absorbed, DEFAULT_INTO, Destination, Goes, HunkChoice, Start, Stay,
};
pub use converge::{
    ChangeChoices, ConvergeAllRequest, ConvergeAuthor, ConvergeMode, ConvergeOutcome,
    ConvergeProposal, ConvergeRequest, ConvergeValue, Converged, ConvergedAll, ConvergedChange,
    DEFAULT_CONVERGE, DescriptionChoice, Divergences, DivergentChange, DivergentCopy, Found,
    InheritedConflict, MergedFile, NumberedLabel, Outside, OutsideReason, ProposalRequest,
    Solution,
};
pub use describe::{DescribeError, Described};
pub use evolog::{ChangeVersion, Evolog, ResolvedPair, VersionOperation};
pub use history::{FileVersion, PreviousVersion, VersionState};
pub use interdiff::{Interdiff, InterdiffSide, Markers, OldSide};
pub use native::{
    CommitEffect, DEFAULT_ALIASES, Freshness, Origin, Rewrite, StackCommit, StackPath,
};
pub use parts::{PartSkipped, Parts, PartsError, PathVersion};
pub use undo::{UndoError, Undoable, Undone};
pub use vcs::split::{
    ChangeKind, LineSide, LineTo, Placement, Split, SplitChange, SplitError, SplitRequest,
    SplitState,
};

use std::collections::HashMap;
use std::error::Error;
use std::slice;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use camino::{Utf8Path, Utf8PathBuf};
use futures::{AsyncReadExt as _, StreamExt as _, TryStreamExt as _};
use jj_lib::annotate::FileAnnotator;
use jj_lib::backend::BackendError;
use jj_lib::backend::{ChangeId, FileId, MergedTreeValue, TreeValue};
use jj_lib::commit::Commit;
use jj_lib::config::StackedConfig;
use jj_lib::conflicts::MIN_CONFLICT_MARKER_LEN;
use jj_lib::default_backend_factories::{
    default_backend_factories, default_working_copy_factories,
};
use jj_lib::fileset::{FilesetAliasesMap, FilesetExpression};
use jj_lib::git::{GitImportOptions, REMOTE_NAME_FOR_LOCAL_GIT_REPO};
use jj_lib::id_prefix::IdPrefixContext;
use jj_lib::local_working_copy::LocalWorkingCopy;
use jj_lib::matchers::EverythingMatcher;
use jj_lib::merged_tree::MergedTree;
use jj_lib::merged_tree_builder::MergedTreeBuilder;
use jj_lib::object_id::ObjectId as _;
use jj_lib::op_store::OperationId;
use jj_lib::ref_name::WorkspaceNameBuf;
use jj_lib::repo::{ReadonlyRepo, Repo as _, RepoLoader};
use jj_lib::repo_path::{RepoPath, RepoPathBuf};
use jj_lib::revset::{
    self, ResolvedRevsetExpression, RevsetAliasesMap, RevsetDiagnostics, RevsetExtensions,
    RevsetFilterPredicate, RevsetParseContext, RevsetResolutionError, RevsetStreamExt as _,
    RevsetWorkspaceContext, SymbolResolver, SymbolResolverExtension, UserRevsetExpression,
};
use jj_lib::rewrite::RebaseOptions;
use jj_lib::settings::UserSettings;
use jj_lib::ui_path::RepoPathUiConverter;
use jj_lib::working_copy::WorkingCopy as _;
use jj_lib::workspace::WorkingCopyFreshness;
use jj_lib::workspace::{DefaultWorkspaceLoaderFactory, Workspace, WorkspaceLoaderFactory as _};
use merge_content::ByteLimit;
use pollster::FutureExt as _;
use vcs::{
    Annotation, ChangeInfo, Conflict, ConflictStyle, ConflictTerm, EntryKind, IdKind, LineOrigin,
    Parent, Pinned, Recorded, RepoKind, Repository, RevSpec, Term, TermContent, Timestamp,
    VcsError, WriteQueue,
};

/// The directory that marks a jj workspace's root.
pub(crate) const JJ_DIR: &str = ".jj";
/// The description jj gives the operation that snapshots the working copy.
const SNAPSHOT_DESCRIPTION: &str = "snapshot working copy";
/// The operation that imports a moved git HEAD, as jj names it.
const IMPORT_HEAD_DESCRIPTION: &str = "import git head";
/// The operations that import git's refs after a snapshot, and export jj's when nothing was
/// imported, as jj names them.
const IMPORT_REFS_DESCRIPTION: &str = "import git refs";
const EXPORT_REFS_DESCRIPTION: &str = "export git refs";
/// The file under the repository directory that jj locks around git's HEAD and refs import
/// and export in a colocated workspace (jj-frontend 0.48 `lock_git_import_export`).
const GIT_IMPORT_EXPORT_LOCK: &str = "git_import_export.lock";
/// The commits jj will not rewrite, as jj-cli builds the set from `immutable_heads()`.
const IMMUTABLE: &str = "::(immutable_heads() | root())";
/// The working copy's parents, in revset syntax.
const PARENT: &str = "@-";
/// triad shows change, commit and operation IDs at this many characters, as `jj log` shows a
/// commit's two IDs; a change's and its commit's show more when shorter prefixes are ambiguous.
pub const SHORT_ID: usize = 8;
const JJ: &str = "jj";
const MILLIS_PER_SECOND: i64 = 1000;
const SECONDS_PER_MINUTE: i32 = 60;

/// Why jj-lib's view of a repository is unusable.
#[derive(Debug, thiserror::Error)]
pub enum JjError {
    /// A conflict with a symlink, submodule or directory among its terms.
    #[error("{0} is not a conflict of files")]
    NotAFileConflict(camino::Utf8PathBuf),
    /// A file for a converge at a path where the solution holds no file.
    #[error("{0} is not a file in the merged commit")]
    NotInSolution(camino::Utf8PathBuf),
    /// `diff --op` with an operation jj cannot resolve.
    #[error("no operation {op}: {reason}")]
    UnknownOperation { op: String, reason: String },
    /// `diff --op` at an operation before the workspace had a working copy.
    #[error("the workspace has no @ at operation {0}")]
    NoWorkingCopyAt(String),
    /// `absorb --move` to a commit outside the ones a hunk may go into.
    #[error("{0} is not a mutable ancestor of @ in --into")]
    NotADestination(String),
    /// `absorb --move` of a whole path into a commit with a later commit that changes the
    /// path: the change would conflict there.
    #[error("change {change} would conflict in {commit}, which changes its path later")]
    WholePathChanged { change: usize, commit: String },
    /// Line choices of a hunk that goes into an existing commit.
    #[error("change {0}: a hunk with line choices can only stay or go into a new commit")]
    LinesIntoExisting(usize),
    /// `--parallel` with a source that has children, which would lose the changes it moves:
    /// `@`, or the change ID of the source that `-r` or `--from` names.
    #[error("{0} has children; --parallel splits only a commit without children")]
    ParallelWithChildren(String),
    /// A source of `split -r` or `absorb --from`, or a copy of `converge`, whose commit ID
    /// names a hidden commit. The write would leave its change one more visible commit.
    #[error("{0} names a hidden commit: a later operation rewrote or abandoned it")]
    HiddenSource(String),
    /// `absorb --apply` at an operation the repository has moved past: the hunk numbers may
    /// name other hunks now.
    #[error("the repository changed since operation {0}; list the hunks again")]
    RepositoryMoved(String),
    /// `converge --review` at an operation the repository has moved past: the user would
    /// examine a proposal for other commits.
    #[error("the repository changed since operation {0}; list the divergent changes again")]
    DivergencesMoved(String),
    /// A `--listed-at` value without the digest of a listing.
    #[error("{0} is not the token of a listing; list the changes again")]
    NotListingToken(String),
    /// A write whose source or changes differ from those of the listing that `--listed-at`
    /// names, at the same operation: the change numbers may name other changes.
    #[error("the changes differ from listing {0}; list the changes again")]
    ListingChanged(String),
    /// A converge of a revset with more than one divergent change, by full change ID.
    #[error(
        "{} changes are divergent; name one with -r 'change_id(CHANGE)': {}",
        .0.len(),
        .0.join(", ")
    )]
    SeveralDivergent(Vec<String>),
    /// Two changes to converge in one operation that each have a copy over the other.
    #[error(
        "a copy of {0} descends from another divergent change, and the other way round; \
         converge one alone with -r 'change_id(CHANGE)'"
    )]
    CrossedChanges(String),
    /// A choice of a converge that names no copy of the change, or several commits.
    #[error("{copy} does not name one copy of {change}")]
    NotACopy { copy: String, change: String },
    /// The parents of a copy that descends from another copy: the solution would be its own
    /// ancestor.
    #[error(
        "{0} is a descendant of another copy; \
         its parents cannot be the parents of the solution"
    )]
    CopyDescends(String),
    /// The undo of a write that is no longer the repository's last operation.
    #[error("the repository changed since the {0}, which is not undone; see jj op log")]
    ChangedSince(Undoable),
    /// A save bound to its preview, at an operation the repository has moved past: the
    /// write could change commits the preview did not name.
    #[error("the repository changed since the preview at operation {0}; nothing is written")]
    ChangedSincePreview(String),
    /// Another program wrote an operation after the write read the repository. The write could
    /// change commits that the user did not see.
    #[error("the repository changed during the write; nothing is written; try again")]
    ChangedDuringWrite,
    /// An update of a stale working copy that holds edits made since it went stale: jj's
    /// `jj workspace update-stale` records them first.
    #[error(
        "the working copy holds edits made while it was stale; \
         run jj workspace update-stale to record them"
    )]
    EditedWhileStale,
    /// A save into a commit whose conflict at the path differs from the one triad read: the
    /// commit was rewritten while the window was open.
    #[error("{path} in {change} changed since triad read it; nothing is written")]
    ConflictChanged { path: camino::Utf8PathBuf, change: String },
    /// jj parsed a saved conflict back with another number of sides than it holds.
    #[error("{path}: jj read back a conflict of {after} sides for one of {before}")]
    SidesChanged { path: camino::Utf8PathBuf, before: usize, after: usize },
}

/// What a revset resolves with: the aliases, and the email `mine()` matches.
#[derive(Default)]
pub(crate) struct Revsets {
    pub aliases: RevsetAliasesMap,
    pub user_email: String,
    /// The commits among which an ID prefix is looked up first; empty for the whole repository.
    pub short_prefixes: String,
}

/// How a caller reads and writes a repository.
#[derive(Debug, Clone, Default)]
pub struct Access {
    /// Where the user's jj config lives; the process's when unset.
    pub config: Option<config::ConfigEnv>,
    /// The most bytes a file read from the store may hold.
    pub limit: ByteLimit,
    /// Where each write waits for its turn; none to write immediately.
    pub write_queue: Option<Arc<dyn WriteQueue>>,
    /// Whether a rewrite can change immutable commits, as `jj --ignore-immutable` does. The root
    /// commit never changes.
    pub ignores_immutable: bool,
}

impl Access {
    /// Load the workspace at `root` with the user's jj config.
    fn load(&self, root: &Utf8Path) -> Result<config::JjConfig, VcsError> {
        let env = self.config.clone().unwrap_or_else(config::ConfigEnv::from_process);
        config::load(&env, root.as_std_path()).map_err(backend("reading jj's config"))
    }

    /// The repository of `workspace`, which has jj's default settings, at its head operation.
    /// Several heads merge with the user's jj config, in a turn of the write queue.
    fn head_repo(
        &self,
        workspace: &Workspace,
        root: &Utf8Path,
    ) -> Result<Arc<ReadonlyRepo>, VcsError> {
        let loader = workspace.repo_loader();
        let head = if let [head] = op_heads(loader)?.as_slice() {
            head.clone()
        } else {
            let _turn = self.write_queue.as_ref().map(|queue| queue.wait(root.as_std_path()));
            head_repo(&self.load(root)?.workspace)?.op_id().clone()
        };
        let operation = loader
            .load_operation(&head)
            .block_on()
            .map_err(backend("loading the head operation"))?;
        loader.load_at(&operation).block_on().map_err(backend("loading the repository"))
    }
}

/// A jj workspace, read through jj-lib at its head operation.
pub struct JjRepository {
    repo: Arc<ReadonlyRepo>,
    workspace: WorkspaceNameBuf,
    root: Utf8PathBuf,
    access: Access,
    /// Where ID prefixes are looked up first in `repo` ([`JjRepository::prefixes`]).
    prefixes: OnceLock<IdPrefixContext>,
}

fn backend<E: Error + Send + Sync + 'static>(context: &'static str) -> impl FnOnce(E) -> VcsError {
    move |error| VcsError::Backend { context, source: Box::new(error) }
}

/// The operation heads of the repository.
fn op_heads(loader: &RepoLoader) -> Result<Vec<OperationId>, VcsError> {
    loader
        .op_heads_store()
        .get_op_heads()
        .block_on()
        .map_err(backend("reading the operation heads"))
}

/// The repository at the workspace's head operation. Several heads merge first into a new
/// operation, as each jj command merges them. The merge can write commits, so `workspace`
/// must have the user's jj config.
fn head_repo(workspace: &Workspace) -> Result<Arc<ReadonlyRepo>, VcsError> {
    workspace
        .repo_loader()
        .load_at_head(Some(workspace.workspace_name()))
        .block_on()
        .map_err(backend("loading the head operation"))
}

/// The workspace at `root`, with jj's default settings and factories.
fn load_workspace(root: &std::path::Path) -> Result<Workspace, VcsError> {
    let settings = UserSettings::from_config_and_home_dir(StackedConfig::with_defaults(), None)
        .map_err(backend("reading jj's default settings"))?;
    DefaultWorkspaceLoaderFactory
        .create(root)
        .map_err(backend("finding the jj workspace"))?
        .load(&settings, &default_backend_factories(), &default_working_copy_factories())
        .map_err(backend("loading the jj workspace"))
}

impl JjRepository {
    /// Read at `repo`'s operation from here on.
    fn set_repo(&mut self, repo: Arc<ReadonlyRepo>) {
        self.repo = repo;
        self.prefixes = OnceLock::new();
    }

    /// The workspace at the root, loaded afresh for its working copy's state.
    fn workspace(&self) -> Result<Workspace, VcsError> {
        load_workspace(self.root.as_std_path())
    }

    /// The workspace holding `start`, searching up from it. The repository is read at its
    /// head operation. Several head operations first merge into one, as in each jj command.
    ///
    /// # Errors
    ///
    /// [`VcsError::NotARepository`] when no ancestor is a jj workspace,
    /// [`VcsError::NotUtf8`] when the workspace root is not UTF-8, [`VcsError::NoWorkingCopy`]
    /// when the workspace has no working-copy commit, and [`VcsError::Backend`] when jj-lib
    /// cannot load it.
    pub fn discover(start: &Utf8Path) -> Result<Self, VcsError> {
        Self::discover_with(start, Access::default())
    }

    /// As [`JjRepository::discover`], with the config, the limit and the write queue of `access`.
    ///
    /// # Errors
    ///
    /// As [`JjRepository::discover`].
    pub fn discover_with(start: &Utf8Path, access: Access) -> Result<Self, VcsError> {
        let found = start
            .ancestors()
            .find(|dir| dir.join(JJ_DIR).is_dir())
            .ok_or_else(|| VcsError::NotARepository(start.to_owned()))?;
        let workspace = load_workspace(found.as_std_path())?;
        let root = Utf8PathBuf::from_path_buf(workspace.workspace_root().to_owned())
            .map_err(VcsError::NotUtf8)?;
        let repo = access.head_repo(&workspace, &root)?;
        let workspace = workspace.workspace_name().to_owned();
        if repo.view().get_wc_commit_id(&workspace).is_none() {
            return Err(VcsError::NoWorkingCopy(root));
        }
        Ok(Self { repo, workspace, root, access, prefixes: OnceLock::new() })
    }

    /// `tree`, a snapshot of `wc_commit`, with `restore`'s conflict back at its path, when
    /// the snapshot stored that path's markers as text over the resolution an earlier save
    /// of the merge left there in the same change. None when the commit holds anything else
    /// at the path, or the markers parse back to no conflict: jj's snapshot stands.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] when the trees or the file cannot be read or written, holding
    /// [`JjError::SidesChanged`] when the markers parse back with another number of sides.
    fn restored(
        &self,
        wc_commit: &Commit,
        tree: &MergedTree,
        restore: &Restore<'_>,
    ) -> Result<Option<MergedTree>, VcsError> {
        let save = restore.save;
        let value_in = |tree: &MergedTree| {
            tree.path_value(&save.repo_path).block_on().map_err(backend("finding a path in a tree"))
        };
        if *wc_commit.change_id() != save.change
            || value_in(&wc_commit.tree())? != *restore.resolution
        {
            return Ok(None);
        }
        let Ok(Some(TreeValue::File { id, .. })) = value_in(tree)?.into_resolved() else {
            return Ok(None);
        };
        let store = tree.store();
        let content = read_blob(store, &save.repo_path, &id, self.access.limit)?;
        let value = native::parse_back(
            store,
            &save.repo_path,
            &save.conflict,
            &content,
            save.marker_length,
        )?;
        if value.is_resolved() {
            return Ok(None);
        }
        let mut builder = MergedTreeBuilder::new(native::widened(tree.clone(), &save.read, &value));
        builder
            .set_or_remove_merge(save.repo_path.clone(), value)
            .map_err(backend("writing the restored conflict"))?;
        builder.write_tree().block_on().map(Some).map_err(backend("writing a tree"))
    }

    /// The repository, taking the user's jj config for its snapshots from `config`.
    #[must_use]
    pub fn with_config(self, config: config::ConfigEnv) -> Self {
        let access = Access { config: Some(config), ..self.access };
        Self { access, prefixes: OnceLock::new(), ..self }
    }

    /// The repository reading at most `limit` bytes of a file from the store.
    #[must_use]
    pub fn with_limit(self, limit: ByteLimit) -> Self {
        Self { access: Access { limit, ..self.access }, ..self }
    }

    /// [`JjRepository::snapshot_in_turn`], in a turn of the write queue.
    fn take_snapshot(
        &mut self,
        description: &str,
        as_snapshot: bool,
        restore: Option<&Restore<'_>>,
    ) -> Result<(), VcsError> {
        let queue = self.access.write_queue.clone();
        let _turn = queue.as_ref().map(|queue| queue.wait(self.root.as_std_path()));
        self.snapshot_in_turn(description, as_snapshot, restore, None)
    }

    /// Snapshot the working copy as jj does before a command, with the user's jj config.
    /// When the snapshot changed the working-copy commit's tree, it is written in an
    /// operation described by `description`, marked as a snapshot when `as_snapshot`: into
    /// the working-copy commit, or into a new commit on it when that one is immutable. In a
    /// colocated workspace, as in jj, git's HEAD is imported before and git's refs after,
    /// under jj's git import and export lock, taken before the head operation loads. The
    /// repository reads at the resulting operation afterwards. With `restore`, a file whose
    /// markers jj stored as text gets the retained conflict back ([`JjRepository::restored`]).
    /// `git_lock` is the git import and export lock when the caller already holds it. The
    /// caller has the turn of the write queue.
    fn snapshot_in_turn(
        &mut self,
        description: &str,
        as_snapshot: bool,
        restore: Option<&Restore<'_>>,
        git_lock: Option<&jj_lib::lock::FileLock>,
    ) -> Result<(), VcsError> {
        let config::JjConfig { mut workspace, snapshot, settings } =
            self.access.load(&self.root)?;
        let name = workspace.workspace_name().to_owned();
        let colocated =
            colocated_git(workspace.repo_loader().store(), workspace.workspace_root()).is_some();
        let _git_lock = (colocated && git_lock.is_none())
            .then(|| lock_git_import_export(&workspace))
            .transpose()?;
        let mut repo = head_repo(&workspace)?;
        if colocated {
            repo = import_git_head(&mut workspace, repo, &name)?;
        }
        let mut locked = workspace
            .start_working_copy_mutation()
            .block_on()
            .map_err(backend("locking the working copy"))?;
        let (mut repo, wc_commit) = fresh_working_copy(repo, &mut locked, &name, &self.root)?;
        let old_tree = wc_commit.tree();
        let (new_tree, _) = locked
            .locked_wc()
            .snapshot(&snapshot.options())
            .block_on()
            .map_err(backend("snapshotting the working copy"))?;
        let restored = match restore {
            Some(restore) => self.restored(&wc_commit, &new_tree, restore)?,
            None => None,
        };
        let restoring = restored.is_some();
        let new_tree = restored.unwrap_or(new_tree);
        let revsets = native::revsets_from(&settings)?;
        if new_tree.tree_ids_and_labels() != old_tree.tree_ids_and_labels() {
            let mut tx = repo.start_transaction();
            tx.set_is_snapshot(as_snapshot);
            tx.set_workspace_name(&name);
            // As jj: an immutable working-copy commit stays as it is, and the snapshot goes
            // into a new commit on it.
            let commit = if self.is_immutable(tx.repo(), &wc_commit, &revsets)? {
                tx.repo_mut().new_commit(vec![wc_commit.id().clone()], new_tree.clone())
            } else {
                tx.repo_mut().rewrite_commit(&wc_commit).block_on().set_tree(new_tree.clone())
            }
            .write()
            .block_on()
            .map_err(backend("writing @"))?;
            tx.repo_mut()
                .set_wc_commit(name.clone(), commit.id().clone())
                .map_err(backend("moving @"))?;
            tx.repo_mut()
                .rebase_descendants()
                .block_on()
                .map_err(backend("rebasing @'s descendants"))?;
            if colocated {
                sync_git(
                    tx.repo_mut(),
                    &name,
                    self.root.as_std_path(),
                    Some(&wc_commit),
                    Some(&commit),
                )?;
            }
            repo = tx
                .commit(description)
                .block_on()
                .map_err(backend("writing the snapshot's operation"))?;
            if restoring {
                // As after `jj undo`: jj writes the conflict out and records the marker
                // length it wrote, which its next snapshot parses the file with. A record
                // without it parses at the least length and misreads marker-like lines.
                locked
                    .locked_wc()
                    .check_out(&commit)
                    .block_on()
                    .map_err(backend("checking out the restored conflict"))?;
            }
        }
        locked
            .finish(repo.op_id().clone())
            .block_on()
            .map_err(backend("saving the working copy's state"))?;
        if colocated {
            repo = self.import_export_git_refs(&mut workspace, repo, &settings, &revsets)?;
        }
        self.set_repo(repo);
        Ok(())
    }

    /// As jj does after its snapshot in a colocated workspace (jj-cli 0.48
    /// `import_export_git_refs`): import git's refs with the user's import settings. When
    /// that changes nothing, move git's HEAD to the working-copy commit's parent and export
    /// jj's refs, in an operation only when that changes something: an operation run with
    /// `--ignore-working-copy` or `--at-op` exports neither. Otherwise rebase the mutable
    /// descendants of what git rewrote, give a working-copy commit that became immutable a new
    /// one on it, move git's HEAD and export jj's refs, commit, and check out a moved
    /// working-copy commit. The repository at the new operation; `repo` when nothing changed.
    fn import_export_git_refs(
        &self,
        workspace: &mut Workspace,
        repo: Arc<ReadonlyRepo>,
        settings: &UserSettings,
        revsets: &Revsets,
    ) -> Result<Arc<ReadonlyRepo>, VcsError> {
        let options = git_import_options(settings)?;
        let mut tx = repo.start_transaction();
        tx.set_workspace_name(&self.workspace);
        let stats = jj_lib::git::import_refs(tx.repo_mut(), &options)
            .block_on()
            .map_err(backend("importing git's refs"))?;
        for name in &stats.failed_ref_names {
            tracing::warn!(%name, "cannot import a ref from git");
        }
        if !tx.repo().has_changes() {
            let wc = tx
                .repo()
                .view()
                .get_wc_commit_id(&self.workspace)
                .map(|id| tx.repo().store().get_commit(id))
                .transpose()
                .map_err(backend("reading @"))?;
            sync_git(
                tx.repo_mut(),
                workspace.workspace_name(),
                workspace.workspace_root(),
                wc.as_ref(),
                wc.as_ref(),
            )?;
            if !tx.repo().has_changes() {
                return Ok(repo);
            }
            return tx
                .commit(EXPORT_REFS_DESCRIPTION)
                .block_on()
                .map_err(backend("writing the export's operation"));
        }
        // Immutable as the repository was before the import: git may rewrite immutable
        // commits, whose immutable descendants stay where they are.
        let immutable =
            self.resolve_expression(repo.as_ref(), IMMUTABLE, revsets, None)?.into_inner().0;
        tx.repo_mut()
            .rebase_descendants_with_options(&immutable, &RebaseOptions::default(), |_, _| {})
            .block_on()
            .map_err(backend("rebasing the descendants of what git rewrote"))?;
        let old_wc = repo
            .view()
            .get_wc_commit_id(&self.workspace)
            .map(|id| repo.store().get_commit(id))
            .transpose()
            .map_err(backend("reading @"))?;
        let mut new_wc = tx
            .repo()
            .view()
            .get_wc_commit_id(&self.workspace)
            .map(|id| tx.repo().store().get_commit(id))
            .transpose()
            .map_err(backend("reading @"))?;
        if let Some(wc) = &new_wc
            && self.is_immutable(tx.repo(), wc, revsets)?
        {
            let fresh = tx
                .repo_mut()
                .new_commit(vec![wc.id().clone()], wc.tree())
                .write()
                .block_on()
                .map_err(backend("writing a new @"))?;
            tx.repo_mut()
                .set_wc_commit(self.workspace.clone(), fresh.id().clone())
                .map_err(backend("moving @"))?;
            new_wc = Some(fresh);
        }
        let moved = new_wc.filter(|new| old_wc.as_ref().is_none_or(|old| old.id() != new.id()));
        sync_git(
            tx.repo_mut(),
            workspace.workspace_name(),
            workspace.workspace_root(),
            old_wc.as_ref(),
            moved.as_ref(),
        )?;
        let repo = tx
            .commit(IMPORT_REFS_DESCRIPTION)
            .block_on()
            .map_err(backend("writing the import's operation"))?;
        if let Some(new) = &moved {
            workspace
                .check_out(repo.op_id().clone(), old_wc.as_ref().map(Commit::tree).as_ref(), new)
                .block_on()
                .map_err(backend("checking out the working copy git's refs moved"))?;
        }
        Ok(repo)
    }

    /// Whether `commit` is one jj will not rewrite in `repo`, with `revsets`.
    fn is_immutable(
        &self,
        repo: &dyn jj_lib::repo::Repo,
        commit: &Commit,
        revsets: &Revsets,
    ) -> Result<bool, VcsError> {
        let expr = format!("{} & ({IMMUTABLE})", commit.id().hex());
        Ok(!self.evaluate(repo, &expr, revsets)?.is_empty())
    }

    /// The commits `expr` names, in jj's revset syntax with the user's revset aliases; at
    /// least one.
    fn resolve(&self, expr: &str) -> Result<Vec<Commit>, VcsError> {
        let commits = self.evaluate_named(self.repo.as_ref(), expr, &self.revsets()?)?;
        if commits.is_empty() {
            return Err(VcsError::UnknownRevision(expr.to_owned()));
        }
        Ok(commits)
    }

    /// The commits the user's `expr` names in `repo`, as [`JjRepository::evaluate`] gives
    /// them; an ID prefix names a commit jj's `revsets.short-prefixes` holds before another.
    fn evaluate_named(
        &self,
        repo: &dyn jj_lib::repo::Repo,
        expr: &str,
        revsets: &Revsets,
    ) -> Result<Vec<Commit>, VcsError> {
        Self::commits_of(
            repo,
            &self.resolve_expression(repo, expr, revsets, Some(self.prefixes()))?,
        )
    }

    /// The commits `expr` names in `repo`, children before parents, with `revsets`; possibly
    /// none. ID prefixes are looked up in the whole repository, as jj looks them up in
    /// `immutable_heads()`.
    fn evaluate(
        &self,
        repo: &dyn jj_lib::repo::Repo,
        expr: &str,
        revsets: &Revsets,
    ) -> Result<Vec<Commit>, VcsError> {
        Self::commits_of(repo, &self.resolve_expression(repo, expr, revsets, None)?)
    }

    fn commits_of(
        repo: &dyn jj_lib::repo::Repo,
        revset: &jj_lib::revset::ResolvedRevset<'_>,
    ) -> Result<Vec<Commit>, VcsError> {
        revset
            .evaluate()
            .map_err(backend("evaluating a revision"))?
            .stream()
            .commits(repo.store())
            .try_collect()
            .block_on()
            .map_err(backend("reading a revision's commits"))
    }

    /// `expr` parsed with `revsets` and resolved in `repo`, unevaluated. `prefixes` says where
    /// ID prefixes are looked up first; none for the whole repository.
    fn resolve_expression<'a>(
        &self,
        repo: &'a dyn jj_lib::repo::Repo,
        expr: &str,
        revsets: &Revsets,
        prefixes: Option<&IdPrefixContext>,
    ) -> Result<jj_lib::revset::ResolvedRevset<'a>, VcsError> {
        let expression = self.parse(expr, revsets)?;
        let no_extensions: [Box<dyn SymbolResolverExtension>; 0] = [];
        // The scope is the one `self.repo` showed its prefixes in, whichever repository
        // `repo` is: a transaction looks up what the user read.
        let resolver = SymbolResolver::new(self.repo.as_ref(), &no_extensions);
        let resolver = match prefixes {
            Some(prefixes) => resolver.with_id_prefix_context(prefixes),
            None => resolver,
        };
        expression
            .resolve_user_expression(repo, &resolver)
            .block_on()
            .map_err(|error| resolution_error(expr, error))
    }

    /// `expr` parsed with `revsets`.
    fn parse(&self, expr: &str, revsets: &Revsets) -> Result<Arc<UserRevsetExpression>, VcsError> {
        let path_converter = RepoPathUiConverter::Fs {
            cwd: self.root.clone().into(),
            base: self.root.clone().into(),
        };
        let fileset_aliases = FilesetAliasesMap::new();
        let extensions = RevsetExtensions::default();
        let context = RevsetParseContext {
            aliases_map: &revsets.aliases,
            local_variables: HashMap::new(),
            user_email: &revsets.user_email,
            current_time: jiff::ZonedDateTime::now(),
            default_ignored_remote: Some(REMOTE_NAME_FOR_LOCAL_GIT_REPO),
            fileset_aliases_map: &fileset_aliases,
            extensions: &extensions,
            workspace: Some(RevsetWorkspaceContext {
                path_converter: &path_converter,
                workspace_name: &self.workspace,
            }),
        };
        revset::parse(&mut RevsetDiagnostics::new(), expr, &context)
            .map_err(backend("parsing a revision"))
    }

    fn read_file(&self, path: &RepoPath, id: &FileId) -> Result<Vec<u8>, VcsError> {
        read_blob(self.repo.store(), path, id, self.access.limit)
    }

    /// `@-`: the working-copy commit's parents in the order it holds them, as `jj diff`
    /// merges them. A revset lists them newest first, which orders a conflict's terms
    /// otherwise.
    fn parents(&self) -> Result<Vec<Commit>, VcsError> {
        self.working_copy_commit()?.parents().block_on().map_err(backend("reading @'s parents"))
    }

    fn working_copy_commit(&self) -> Result<Commit, VcsError> {
        let id = self
            .repo
            .view()
            .get_wc_commit_id(&self.workspace)
            .ok_or_else(|| VcsError::NoWorkingCopy(self.root.clone()))?;
        self.repo.store().get_commit(id).map_err(backend("reading @"))
    }

    /// The commit `id` names: the full ID of a commit jj's index holds. No revset is parsed.
    fn commit_by_id(&self, id: &vcs::CommitId) -> Result<Commit, VcsError> {
        let jj_id = self.full_id(id)?;
        let indexed =
            self.repo.index().has_id(&jj_id).block_on().map_err(backend("looking up a commit"))?;
        if !indexed {
            return Err(VcsError::UnknownRevision(id.to_string()));
        }
        self.repo.store().get_commit(&jj_id).map_err(backend("reading a commit"))
    }

    /// The commit `id` names: the full ID of a commit that the store holds, such as one that
    /// a dry run leaves out of the index.
    pub(crate) fn stored_commit(&self, id: &vcs::CommitId) -> Result<Commit, VcsError> {
        self.repo.store().get_commit(&self.full_id(id)?).map_err(|error| match error {
            BackendError::ObjectNotFound { .. } => VcsError::UnknownRevision(id.to_string()),
            error => backend("reading a commit")(error),
        })
    }

    /// `id` as jj holds it, when it has the length of a full ID.
    fn full_id(&self, id: &vcs::CommitId) -> Result<jj_lib::backend::CommitId, VcsError> {
        jj_lib::backend::CommitId::try_from_hex(id.as_str())
            .filter(|jj_id| jj_id.as_bytes().len() == self.repo.store().commit_id_length())
            .ok_or_else(|| VcsError::UnknownRevision(id.to_string()))
    }

    /// The one nearest common ancestor of the commits `one` and the commits `two`. None when
    /// there is none, or several.
    fn single_merge_base(
        &self,
        one: &[jj_lib::backend::CommitId],
        two: &[jj_lib::backend::CommitId],
    ) -> Result<Option<jj_lib::backend::CommitId>, VcsError> {
        let bases = self
            .repo
            .index()
            .common_ancestors(one, two)
            .block_on()
            .map_err(backend("finding a merge base"))?;
        Ok(<[_; 1]>::try_from(bases).ok().map(|[base]| base))
    }

    /// The tree of `rev`, the merge of its commits' trees when it names several.
    fn tree_at(&self, rev: &RevSpec) -> Result<MergedTree, VcsError> {
        let commits = match rev {
            RevSpec::Index => return Err(VcsError::NoIndex(JJ)),
            RevSpec::Expr(expr) if expr == PARENT => self.parents()?,
            RevSpec::Expr(expr) => self.resolve(expr)?,
            RevSpec::Commit(id) => vec![self.commit_by_id(id)?],
            RevSpec::Merge(ids) => {
                ids.iter().map(|id| self.commit_by_id(id)).collect::<Result<_, _>>()?
            }
            RevSpec::Empty => return Ok(self.repo.store().empty_merged_tree()),
        };
        jj_lib::rewrite::merge_commit_trees(self.repo.as_ref(), &commits)
            .block_on()
            .map_err(backend("merging a revision's trees"))
    }

    /// What one term of a conflict holds; `Absent` without a value.
    fn term_content(
        &self,
        path: &RepoPath,
        value: Option<&TreeValue>,
    ) -> Result<TermContent, VcsError> {
        Ok(match value {
            None => TermContent::Absent,
            Some(TreeValue::File { id, executable, .. }) => {
                TermContent::File { bytes: self.read_file(path, id)?, executable: *executable }
            }
            Some(TreeValue::Symlink(_)) => TermContent::Other(EntryKind::Symlink),
            Some(TreeValue::GitSubmodule(_)) => TermContent::Other(EntryKind::Submodule),
            Some(TreeValue::Tree(_)) => TermContent::Other(EntryKind::Directory),
        })
    }

    /// The conflict at `path` in `commit`'s tree: its adds are the sides and its removes the
    /// bases, in jj's order, each labelled from the tree. None when the path is resolved.
    fn conflict_in(&self, commit: &Commit, path: &Utf8Path) -> Result<Option<Conflict>, VcsError> {
        self.conflict_in_tree(&commit.tree(), path)
    }

    /// The conflict at `path` in `tree`; none where the path is resolved.
    pub(crate) fn conflict_in_tree(
        &self,
        tree: &MergedTree,
        path: &Utf8Path,
    ) -> Result<Option<Conflict>, VcsError> {
        let repo_path = RepoPathBuf::from_relative_path(path)
            .map_err(|_| VcsError::OutsideRepository(path.to_owned()))?;
        let value =
            tree.path_value(&repo_path).block_on().map_err(backend("finding a path in a tree"))?;
        if value.is_resolved() {
            return Ok(None);
        }
        let (value, labels) = native::simplified(&value, tree.labels());
        let terms = |values: &mut dyn Iterator<Item = &Option<TreeValue>>, side: bool| {
            values
                .enumerate()
                .map(|(index, value)| {
                    let label = if side { labels.get_add(index) } else { labels.get_remove(index) };
                    self.term_content(&repo_path, value.as_ref()).map(|content| ConflictTerm {
                        term: Term { label: label.map(str::to_owned), change: None },
                        content,
                    })
                })
                .collect::<Result<Vec<_>, _>>()
        };
        Ok(Some(Conflict {
            path: path.to_owned(),
            sides: terms(&mut value.adds(), true)?,
            bases: terms(&mut value.removes(), false)?,
        }))
    }

    fn change_info(&self, commit: &Commit) -> Result<ChangeInfo, VcsError> {
        let unique = self.unique_prefixes(commit)?;
        let id = |hex: &str, unique: Option<usize>| prefix::short(hex, unique.unwrap_or_default());
        let full = vcs::FullIds {
            commit: commit.id().hex(),
            change: Some(commit.change_id().reverse_hex()),
        };
        Ok(ChangeInfo {
            commit: id(&full.commit, unique.commit),
            change_id: full.change.as_deref().map(|change| id(change, unique.change)),
            full,
            summary: commit
                .description()
                .lines()
                .next()
                .filter(|line| !line.is_empty())
                .map(str::to_owned),
            unique,
        })
    }
}

impl JjRepository {
    /// Commit `id`'s change, author and author time.
    fn origin(&self, commit: &Commit) -> Result<LineOrigin, VcsError> {
        let author = commit.author();
        let visible = native::visible_offsets(self.repo.as_ref(), commit.change_id())?;
        Ok(LineOrigin {
            change: self.change_info(commit)?,
            description: commit.description().to_owned(),
            author: author.name.clone(),
            time: timestamp(&author.timestamp),
            working_copy: self.repo.view().get_wc_commit_id(&self.workspace) == Some(commit.id()),
            divergence: native::divergence_among(&visible, commit),
            hidden: native::is_hidden(&visible, commit),
        })
    }
}

/// The merge of the trees of `ids`, or the commit when there is one.
fn merge_of(ids: Vec<vcs::CommitId>) -> RevSpec {
    match <[vcs::CommitId; 1]>::try_from(ids) {
        Ok([id]) => RevSpec::Commit(id),
        Err(ids) => RevSpec::Merge(ids),
    }
}

/// `id` as the `vcs` crate names a commit: its full hex.
fn commit_id(id: &jj_lib::backend::CommitId) -> vcs::CommitId {
    vcs::CommitId::new(id.hex())
}

/// The timestamp of jj, in milliseconds with an offset in minutes, as seconds. Milliseconds
/// round down, thus a time before the epoch keeps its second.
pub(crate) fn timestamp(time: &jj_lib::backend::Timestamp) -> Timestamp {
    Timestamp {
        seconds: time.timestamp.0.div_euclid(MILLIS_PER_SECOND),
        offset_seconds: time.tz_offset * SECONDS_PER_MINUTE,
    }
}

fn resolution_error(expr: &str, error: RevsetResolutionError) -> VcsError {
    match error {
        RevsetResolutionError::NoSuchRevision { .. }
        | RevsetResolutionError::EmptyString
        | RevsetResolutionError::WorkspaceMissingWorkingCopy { .. } => {
            VcsError::UnknownRevision(expr.to_owned())
        }
        RevsetResolutionError::AmbiguousCommitIdPrefix(_)
        | RevsetResolutionError::AmbiguousChangeIdPrefix(_)
        | RevsetResolutionError::DivergentChangeId { .. }
        | RevsetResolutionError::ConflictedRef { .. } => {
            VcsError::AmbiguousRevision(expr.to_owned())
        }
        other => backend("resolving a revision")(other),
    }
}

impl Repository for JjRepository {
    fn kind(&self) -> RepoKind {
        RepoKind::Jj
    }

    fn root(&self) -> &Utf8Path {
        &self.root
    }

    /// A revision naming several commits reads from the merge of their trees, as jj does for
    /// a merge commit's parents.
    fn file_at(&self, path: &Utf8Path, rev: &RevSpec) -> Result<Option<Vec<u8>>, VcsError> {
        let repo_path = RepoPathBuf::from_relative_path(path)
            .map_err(|_| VcsError::OutsideRepository(path.to_owned()))?;
        let tree = self.tree_at(rev)?;
        let Some(id) = file_id(&tree, &repo_path, path, &rev.to_string())? else {
            return Ok(None);
        };
        self.read_file(&repo_path, &id).map(Some)
    }

    fn tree(&self, rev: &RevSpec) -> Result<Box<dyn vcs::Tree + '_>, VcsError> {
        let tree = self.tree_at(rev)?;
        Ok(Box::new(JjTree { repo: self, tree, named: rev.to_string() }))
    }

    /// `@-`, titled by its change ID and summary; untitled when the working copy is a merge.
    fn default_parent(&self, _path: &Utf8Path) -> Result<Parent, VcsError> {
        let term = match self.resolve(PARENT)?.as_slice() {
            [commit] => Term { label: None, change: Some(self.change_info(commit)?) },
            _ => Term::default(),
        };
        Ok(Parent { rev: RevSpec::Expr(PARENT.to_owned()), term })
    }
    /// jj-lib's annotation over every commit.
    fn annotate(
        &self,
        path: &Utf8Path,
        id: &vcs::CommitId,
    ) -> Result<Option<Annotation>, VcsError> {
        let repo_path = RepoPathBuf::from_relative_path(path)
            .map_err(|_| VcsError::OutsideRepository(path.to_owned()))?;
        let commit = self.commit_by_id(id)?;
        if file_id(&commit.tree(), &repo_path, path, id.as_str())?.is_none() {
            return Ok(None);
        }
        let mut annotator = FileAnnotator::from_commit(&commit, &repo_path)
            .block_on()
            .map_err(backend("reading a file to annotate"))?;
        annotator
            .compute(self.repo.as_ref(), &ResolvedRevsetExpression::all())
            .block_on()
            .map_err(backend("annotating a file"))?;
        let annotation = annotator.to_annotation();
        // Over every commit no line's origin lies outside the domain, so `Err` does not occur;
        // it would name the commit where the search stopped, which is the best origin known.
        let runs = annotation
            .lines()
            .enumerate()
            .map(|(line, (id, _))| (line..line + 1, id.unwrap_or_else(|id| id)));
        Annotation::from_runs(runs, |commit: &&Commit| self.origin(commit)).map(Some)
    }

    fn commits(&self, rev: &str) -> Result<Vec<vcs::CommitId>, VcsError> {
        Ok(self.resolve(rev)?.iter().map(|commit| vcs::CommitId::new(commit.id().hex())).collect())
    }

    fn describe(&self, id: &vcs::CommitId) -> Result<LineOrigin, VcsError> {
        self.origin(&self.commit_by_id(id)?)
    }

    /// `heads(::@- & files(path))`. jj's filter compares a merge with the merge of its parents.
    fn last_changes(&self, path: &Utf8Path) -> Result<Vec<vcs::CommitId>, VcsError> {
        const CONTEXT: &str = "finding the last change of a file";
        let repo_path = RepoPathBuf::from_relative_path(path)
            .map_err(|_| VcsError::OutsideRepository(path.to_owned()))?;
        let file = RevsetFilterPredicate::File(FilesetExpression::file_path(repo_path));
        let parents = self.working_copy_commit()?.parent_ids().to_vec();
        let changes: Vec<jj_lib::backend::CommitId> = ResolvedRevsetExpression::commits(parents)
            .ancestors()
            .filtered(file)
            .heads()
            .evaluate(self.repo.as_ref())
            .map_err(backend(CONTEXT))?
            .stream()
            .try_collect()
            .block_on()
            .map_err(backend(CONTEXT))?;
        Ok(changes.iter().map(commit_id).collect())
    }

    fn merge_base(
        &self,
        one: &vcs::CommitId,
        two: &vcs::CommitId,
    ) -> Result<Option<vcs::CommitId>, VcsError> {
        let (one, two) = (self.commit_by_id(one)?, self.commit_by_id(two)?);
        Ok(self
            .single_merge_base(slice::from_ref(one.id()), slice::from_ref(two.id()))?
            .map(|base| commit_id(&base)))
    }

    fn parents(&self, id: &vcs::CommitId) -> Result<Vec<vcs::CommitId>, VcsError> {
        Ok(self.commit_by_id(id)?.parent_ids().iter().map(commit_id).collect())
    }

    fn name_of(&self, id: &vcs::CommitId) -> Result<String, VcsError> {
        let commit = self.commit_by_id(id)?;
        let info = self.change_info(&commit)?;
        let copies = native::visible_offsets(self.repo.as_ref(), commit.change_id())?;
        let number = copies.iter().find(|(_, copy)| copy == commit.id()).map(|(number, _)| number);
        Ok(match number {
            Some(_) if copies.len() == 1 => info.id(IdKind::Change).to_owned(),
            Some(number) => format!("{}/{number}", info.id(IdKind::Change)),
            None => info.commit,
        })
    }

    fn before(&self, id: &vcs::CommitId) -> Result<Pinned, VcsError> {
        let commit = self.commit_by_id(id)?;
        Ok(Pinned {
            name: format!("{}-", self.name_of(id)?),
            rev: merge_of(commit.parent_ids().iter().map(commit_id).collect()),
        })
    }

    fn conflicts(&self) -> Result<Vec<Utf8PathBuf>, VcsError> {
        // The tree walk gives paths in jj's order, component by component.
        self.working_copy_commit()?
            .tree()
            .conflicts()
            .map(|(path, value)| {
                value.map_err(backend("reading a conflict"))?;
                Ok(Utf8PathBuf::from(path.as_internal_file_string()))
            })
            .try_collect()
            .block_on()
    }

    /// The working copy's record of `path`. A record of another value than the working-copy
    /// commit's is stale: the file on disk is not the conflict `read_conflict` reads.
    fn recorded(&self, path: &Utf8Path) -> Result<Option<Recorded>, VcsError> {
        let repo_path = RepoPathBuf::from_relative_path(path)
            .map_err(|_| VcsError::OutsideRepository(path.to_owned()))?;
        let workspace = self.workspace()?;
        let local = workspace
            .working_copy()
            .downcast_ref::<LocalWorkingCopy>()
            .ok_or(VcsError::NoWorkingCopy(self.root.clone()))?;
        let states = local.file_states().map_err(backend("reading the working copy's state"))?;
        let Some(state) = states.get(&repo_path) else {
            return Ok(None);
        };
        let value = |tree: &MergedTree| {
            tree.path_value(&repo_path).block_on().map_err(backend("finding a path in a tree"))
        };
        let on_disk = value(local.tree().map_err(backend("reading the working copy's tree"))?)?;
        if on_disk != value(&self.working_copy_commit()?.tree())? {
            return Err(VcsError::StaleWorkingCopy(path.to_owned()));
        }
        let marker_length = state
            .materialized_conflict_data
            .map(|data| usize::try_from(data.conflict_marker_len))
            .transpose()
            .map_err(backend("reading a marker length"))?;
        Ok(Some(Recorded { marker_length }))
    }

    /// The terms of the working-copy commit's merged tree value: its adds are the sides and
    /// its removes the bases, in jj's order.
    fn read_conflict(&self, path: &Utf8Path) -> Result<Option<Conflict>, VcsError> {
        self.conflict_in(&self.working_copy_commit()?, path)
    }

    fn merge_candidates(&self) -> Result<vcs::MergeCandidates, VcsError> {
        let wc = self.working_copy_commit()?;
        let parents = wc.parent_ids();
        // jj merges the parents in order, each over its merge base with those before it.
        let bases = (1..parents.len())
            .map(|n| self.single_merge_base(&parents[..n], &parents[n..=n]))
            .collect::<Result<Option<Vec<_>>, _>>()?
            .unwrap_or_default();
        let every = std::iter::once(wc.id()).chain(parents).chain(&bases).map(commit_id);
        let shared = every.fold(Vec::new(), |mut shared, id| {
            if !shared.contains(&id) {
                shared.push(id);
            }
            shared
        });
        Ok(vcs::MergeCandidates { shared, ..vcs::MergeCandidates::default() })
    }

    fn copy_candidates(&self) -> Result<Vec<vcs::CommitId>, VcsError> {
        let wc = self.working_copy_commit()?;
        let parent = match wc.parent_ids() {
            [parent] => Some(parent),
            _ => None,
        };
        Ok(parent.into_iter().chain([wc.id()]).map(commit_id).collect())
    }

    fn working_copy_id(&self) -> Result<Option<vcs::CommitId>, VcsError> {
        Ok(Some(commit_id(self.working_copy_commit()?.id())))
    }

    fn index_base(&self) -> Result<Option<vcs::CommitId>, VcsError> {
        Ok(None)
    }

    /// A revset may name several commits: the pin is their union, which reads as the merge
    /// of their trees.
    fn pin(&self, rev: &str) -> Result<Pinned, VcsError> {
        let commits = if rev == PARENT { self.parents()? } else { self.resolve(rev)? };
        let ids = commits.iter().map(|commit| commit_id(commit.id())).collect();
        Ok(Pinned { name: rev.to_owned(), rev: merge_of(ids) })
    }

    fn default_base(&self) -> Result<Pinned, VcsError> {
        self.pin(PARENT)
    }

    fn working_tree(&self) -> Result<Box<dyn vcs::Tree + '_>, VcsError> {
        self.tree(&RevSpec::Commit(commit_id(self.working_copy_commit()?.id())))
    }

    fn conflict_style(&self) -> Result<Option<ConflictStyle>, VcsError> {
        Ok(None)
    }

    /// `rev`'s tree, the merge of its commits' trees when it names several, against the
    /// working-copy commit's.
    fn changed_paths(&self, rev: &RevSpec) -> Result<Vec<Utf8PathBuf>, VcsError> {
        let from = self.tree_at(rev)?;
        let to = self.working_copy_commit()?.tree();
        let mut paths = Vec::new();
        let mut stream = from.diff(&to, &EverythingMatcher);
        while let Some(entry) = stream.next().block_on() {
            entry.values.map_err(backend("comparing the trees"))?;
            paths.push(Utf8PathBuf::from(entry.path.as_internal_file_string()));
        }
        Ok(paths)
    }

    fn snapshot(&mut self) -> Result<(), VcsError> {
        self.take_snapshot(SNAPSHOT_DESCRIPTION, true, None)
    }

    fn conflict_save(
        &self,
        path: &Utf8Path,
    ) -> Result<Option<Arc<dyn vcs::ConflictSave>>, VcsError> {
        let repo_path = RepoPathBuf::from_relative_path(path)
            .map_err(|_| VcsError::OutsideRepository(path.to_owned()))?;
        let wc = self.working_copy_commit()?;
        let read = wc.tree();
        let conflict =
            read.path_value(&repo_path).block_on().map_err(backend("finding a path in a tree"))?;
        if conflict.is_resolved() {
            return Ok(None);
        }
        // jj parses markers with the length it wrote them with, else its least.
        let marker_length = self
            .recorded(path)?
            .and_then(|recorded| recorded.marker_length)
            .unwrap_or(MIN_CONFLICT_MARKER_LEN);
        Ok(Some(Arc::new(ConflictSave {
            root: self.root.clone(),
            access: self.access.clone(),
            path: path.to_owned(),
            repo_path,
            change: wc.change_id().clone(),
            read,
            conflict,
            marker_length,
            resolution: Mutex::new(None),
        })))
    }

    fn refresh(&mut self) -> Result<(), VcsError> {
        self.set_repo(self.access.head_repo(&self.workspace()?, &self.root)?);
        Ok(())
    }

    /// Not marked as a snapshot, so `jj undo` reverts it as any other operation.
    fn record_save(&mut self, path: &Utf8Path, _resolved: bool) -> Result<(), VcsError> {
        RepoPathBuf::from_relative_path(path)
            .map_err(|_| VcsError::OutsideRepository(path.to_owned()))?;
        self.take_snapshot(&save_description(path), false, None)
    }
}

/// The description of the operation that records a save of `path`.
fn save_description(path: &Utf8Path) -> String {
    format!("save {path} in triad")
}

/// A conflict in the working-copy commit, retained across the saves of one merge.
#[derive(Debug)]
struct ConflictSave {
    root: Utf8PathBuf,
    access: Access,
    path: Utf8PathBuf,
    repo_path: RepoPathBuf,
    /// The change whose working-copy commit held the conflict.
    change: ChangeId,
    /// That commit's tree, whose labels a restored conflict takes.
    read: MergedTree,
    conflict: MergedTreeValue,
    /// The marker length jj parses the file's markers with.
    marker_length: usize,
    /// The value the last resolved save left at the path in the change; none before one and
    /// after any other save.
    resolution: Mutex<Option<MergedTreeValue>>,
}

/// What a save with markers needs to put a [`ConflictSave`]'s conflict back.
struct Restore<'a> {
    save: &'a ConflictSave,
    /// The value the last resolved save left at the path.
    resolution: &'a MergedTreeValue,
}

impl vcs::ConflictSave for ConflictSave {
    /// jj records every save: its snapshot takes in the working copy, whatever it holds.
    fn save(&self, resolved: bool) -> Result<vcs::SaveRecord, VcsError> {
        // A panic in another save leaves the last value written, which is still accurate.
        let mut resolution = self.resolution.lock().unwrap_or_else(PoisonError::into_inner);
        let mut repo = JjRepository::discover_with(&self.root, self.access.clone())?;
        let restore = resolution
            .as_ref()
            .filter(|_| !resolved)
            .map(|resolution| Restore { save: self, resolution });
        repo.take_snapshot(&save_description(&self.path), false, restore.as_ref())?;
        let wc = repo.working_copy_commit()?;
        *resolution = if resolved && *wc.change_id() == self.change {
            let value = wc
                .tree()
                .path_value(&self.repo_path)
                .block_on()
                .map_err(backend("finding a path in a tree"))?;
            value.is_resolved().then_some(value)
        } else {
            None
        };
        Ok(vcs::SaveRecord::Recorded)
    }

    /// Snapshot the working copy, so jj holds what the file has on disk before it goes.
    /// A snapshot leaves out a new file that is ignored, too large or not tracked by config.
    fn prepare_removal(&self, as_written: bool) -> Result<(), VcsError> {
        let mut repo = JjRepository::discover_with(&self.root, self.access.clone())?;
        repo.snapshot()?;
        let held = repo
            .working_copy_commit()?
            .tree()
            .path_value(&self.repo_path)
            .block_on()
            .map_err(backend("finding a path in a tree"))?;
        if as_written || !held.is_absent() { Ok(()) } else { Err(VcsError::UnstoredFile) }
    }
}

/// `repo` and its working-copy commit for the workspace `name`, at the operation the locked
/// working copy last recorded when that operation is newer: jj's check before a snapshot.
///
/// # Errors
///
/// [`VcsError::StaleWorkspace`] when the working copy is behind or beside the repository's
/// operation, and [`VcsError::Backend`] when an operation or commit cannot be read.
fn fresh_working_copy(
    repo: Arc<ReadonlyRepo>,
    locked: &mut jj_lib::workspace::LockedWorkspace<'_>,
    name: &jj_lib::ref_name::WorkspaceName,
    root: &Utf8Path,
) -> Result<(Arc<ReadonlyRepo>, Commit), VcsError> {
    let wc_commit = |repo: &ReadonlyRepo| {
        let id = repo
            .view()
            .get_wc_commit_id(name)
            .ok_or_else(|| VcsError::NoWorkingCopy(root.to_owned()))?;
        repo.store().get_commit(id).map_err(backend("reading @"))
    };
    let commit = wc_commit(&repo)?;
    match WorkingCopyFreshness::check_stale(locked.locked_wc(), &commit, &repo)
        .block_on()
        .map_err(backend("reading the working copy's operation"))?
    {
        WorkingCopyFreshness::Fresh => Ok((repo, commit)),
        WorkingCopyFreshness::Updated(operation) => {
            let repo = repo
                .loader()
                .load_at(&operation)
                .block_on()
                .map_err(backend("loading the working copy's operation"))?;
            let commit = wc_commit(&repo)?;
            Ok((repo, commit))
        }
        WorkingCopyFreshness::WorkingCopyStale | WorkingCopyFreshness::SiblingOperation => {
            Err(VcsError::StaleWorkspace(root.to_owned()))
        }
    }
}

/// As jj does before its snapshot in a colocated workspace: when git's HEAD moved since jj
/// last read it, import it, check out a new working-copy commit on it, and reset the working
/// copy's record to that commit without touching the files, which git already updated. The
/// repository at the new operation; `repo` when HEAD did not move.
fn import_git_head(
    workspace: &mut Workspace,
    repo: Arc<ReadonlyRepo>,
    name: &WorkspaceNameBuf,
) -> Result<Arc<ReadonlyRepo>, VcsError> {
    let mut tx = repo.start_transaction();
    jj_lib::git::import_head(tx.repo_mut(), name, workspace.workspace_root())
        .block_on()
        .map_err(backend("importing git's HEAD"))?;
    if !tx.repo().has_changes() {
        return Ok(repo);
    }
    let Some(head) = tx.repo().view().git_head(name).as_normal().cloned() else {
        // git's HEAD is unborn: jj records that and keeps its working-copy commit.
        return tx
            .commit(IMPORT_HEAD_DESCRIPTION)
            .block_on()
            .map_err(backend("writing the import's operation"));
    };
    let head = tx.repo().store().get_commit(&head).map_err(backend("reading git's HEAD commit"))?;
    let wc_commit = tx
        .repo_mut()
        .check_out(name.clone(), &head)
        .block_on()
        .map_err(backend("checking out git's HEAD"))?;
    let mut locked = workspace
        .start_working_copy_mutation()
        .block_on()
        .map_err(backend("locking the working copy"))?;
    locked
        .locked_wc()
        .reset(&wc_commit)
        .block_on()
        .map_err(backend("resetting the working copy to git's HEAD"))?;
    tx.repo_mut().rebase_descendants().block_on().map_err(backend("rebasing @'s descendants"))?;
    let repo = tx
        .commit(IMPORT_HEAD_DESCRIPTION)
        .block_on()
        .map_err(backend("writing the import's operation"))?;
    locked
        .finish(repo.op_id().clone())
        .block_on()
        .map_err(backend("saving the working copy's state"))?;
    Ok(repo)
}

/// As jj does before it commits in workspace `name` at `root`, colocated with git: move
/// git's HEAD to the first parent of `new`, a working-copy commit that replaced `old`, and
/// update git's index to match, then export jj's refs.
fn sync_git(
    repo: &mut jj_lib::repo::MutableRepo,
    name: &jj_lib::ref_name::WorkspaceName,
    root: &std::path::Path,
    old: Option<&Commit>,
    new: Option<&Commit>,
) -> Result<(), VcsError> {
    if let Some(new) = new {
        jj_lib::git::reset_head(repo, name, root, (old, new))
            .block_on()
            .map_err(backend("moving git's HEAD"))?;
    }
    export_refs(repo)
}

/// Export jj's bookmarks and tags to the colocated git repository, as jj does after each
/// command, so a bookmark the snapshot moved with `@` moves in git too. A ref git holds
/// otherwise than jj last saw stays as it is, as in jj; the next jj command reports it.
fn export_refs(repo: &mut jj_lib::repo::MutableRepo) -> Result<(), VcsError> {
    let stats = jj_lib::git::export_refs(repo).map_err(backend("exporting refs to git"))?;
    for (symbol, reason) in stats.failed_bookmarks.iter().chain(&stats.failed_tags) {
        tracing::warn!(%symbol, %reason, "cannot export a ref to git");
    }
    Ok(())
}

/// git's repository at the workspace root when the workspace is colocated with it, as jj
/// finds it; none for an internal git store.
fn colocated_git(store: &jj_lib::store::Store, root: &std::path::Path) -> Option<gix::Repository> {
    jj_lib::git::get_git_backend(store).ok()?.open_git_repo_at_workdir(root).ok()
}

/// The bytes of the file `id` at `path` in `store`, at most `limit` of them. A git store
/// gives the object's size from its header, checked before the object is read; jj's own
/// read of a git blob holds the whole object first.
fn read_blob(
    store: &jj_lib::store::Store,
    path: &RepoPath,
    id: &FileId,
    limit: ByteLimit,
) -> Result<Vec<u8>, VcsError> {
    if let Ok(git) = jj_lib::git::get_git_repo(store) {
        let id = gix::ObjectId::try_from(id.as_bytes()).map_err(backend("reading a file ID"))?;
        let header = git.find_header(id).map_err(backend("reading a file's header"))?;
        limit.check(header.size())?;
        let blob = git
            .find_object(id)
            .map_err(backend("reading a file"))?
            .try_into_blob()
            .map_err(backend("reading a file"))?;
        return Ok(blob.detach().data);
    }
    let reader = store.read_file(path, id).block_on().map_err(backend("opening a file"))?;
    let mut bytes = Vec::new();
    reader
        .take(limit.probe())
        .read_to_end(&mut bytes)
        .block_on()
        .map_err(backend("reading a file"))?;
    limit.check(bytes.len() as u64)?;
    Ok(bytes)
}

/// jj's git import and export lock, held until the guard drops; another jj process waits
/// for it before it loads the repository. jj-lib has the lock type but not the file's name,
/// which must be jj's own for the two to exclude each other.
fn lock_git_import_export(workspace: &Workspace) -> Result<jj_lib::lock::FileLock, VcsError> {
    jj_lib::lock::FileLock::lock(workspace.repo_path().join(GIT_IMPORT_EXPORT_LOCK))
        .map_err(backend("locking git's import and export"))
}

/// The options jj imports git's refs with (jj-cli 0.48 `load_git_import_options`): the
/// `git.*` settings, and each remote's `auto-track-bookmarks` as a string pattern.
fn git_import_options(settings: &UserSettings) -> Result<GitImportOptions, VcsError> {
    let git = jj_lib::git::GitSettings::from_settings(settings)
        .map_err(backend("reading jj's git settings"))?;
    let remotes = settings.remote_settings().map_err(backend("reading jj's remote settings"))?;
    let remote_auto_track_bookmarks = remotes
        .into_iter()
        .filter_map(|(name, remote)| remote.auto_track_bookmarks.map(|text| (name, text)))
        .map(|(name, text)| {
            let expr = revset::parse_string_expression(&mut RevsetDiagnostics::new(), &text)
                .map_err(backend("parsing a remote's auto-track-bookmarks"))?;
            Ok((name, expr.to_matcher()))
        })
        .collect::<Result<_, VcsError>>()?;
    Ok(GitImportOptions {
        abandon_unreachable_commits: git.abandon_unreachable_commits,
        record_synthetic_predecessors: git.record_synthetic_predecessors,
        remote_auto_track_bookmarks,
    })
}

/// A revision's tree, from [`Repository::tree`], with the revision as an error names it.
struct JjTree<'r> {
    repo: &'r JjRepository,
    tree: MergedTree,
    named: String,
}

impl vcs::Tree for JjTree<'_> {
    fn entry(&self, path: &Utf8Path) -> Result<TermContent, VcsError> {
        let repo_path = RepoPathBuf::from_relative_path(path)
            .map_err(|_| VcsError::OutsideRepository(path.to_owned()))?;
        let value = self
            .tree
            .path_value(&repo_path)
            .block_on()
            .map_err(backend("finding a path in a tree"))?;
        match value.into_resolved() {
            Ok(value) => self.repo.term_content(&repo_path, value.as_ref()),
            Err(_) => Err(VcsError::Conflicted { path: path.to_owned(), rev: self.named.clone() }),
        }
    }
}

/// The file that `path` holds in `tree`: `None` when it is no file there.
///
/// # Errors
///
/// [`VcsError::Conflicted`] when the path is conflicted in `tree`, which `expr` named.
fn file_id(
    tree: &MergedTree,
    repo_path: &RepoPath,
    path: &Utf8Path,
    expr: &str,
) -> Result<Option<FileId>, VcsError> {
    let value =
        tree.path_value(repo_path).block_on().map_err(backend("finding a path in a tree"))?;
    match value.into_resolved() {
        Ok(Some(TreeValue::File { id, .. })) => Ok(Some(id)),
        Ok(_) => Ok(None),
        Err(_) => Err(VcsError::Conflicted { path: path.to_owned(), rev: expr.to_owned() }),
    }
}

#[cfg(test)]
mod tests {
    use jj_lib::backend::MillisSinceEpoch;

    use super::*;

    fn jj_time(millis: i64, tz_offset: i32) -> jj_lib::backend::Timestamp {
        jj_lib::backend::Timestamp { timestamp: MillisSinceEpoch(millis), tz_offset }
    }

    #[test]
    fn a_timestamp_converts_to_seconds_and_an_offset_in_seconds() {
        // 2001-02-03T04:05:06.789+05:30
        assert_eq!(
            timestamp(&jj_time(981_173_106_789, 330)),
            Timestamp { seconds: 981_173_106, offset_seconds: 19_800 }
        );
    }

    #[test]
    fn a_timestamp_before_the_epoch_rounds_down_and_keeps_a_negative_offset() {
        // 1969-12-31T23:59:58.500-08:00
        assert_eq!(
            timestamp(&jj_time(-1_500, -480)),
            Timestamp { seconds: -2, offset_seconds: -28_800 }
        );
    }
}
