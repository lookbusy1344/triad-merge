//! jj-native operations (spec §1.2, `DESIGN.md` part I): what git cannot record, reached
//! through `JjRepository`'s own API. Every write snapshots the working copy first, rewrites
//! in one transaction, rebases the descendants, and checks out a moved working-copy commit.

use std::collections::{HashMap, HashSet};

use camino::{Utf8Path, Utf8PathBuf};
use futures::{StreamExt as _, TryStreamExt as _};
use jj_lib::backend::{
    ChangeId, CommitId, CopyId, MergedTreeValue, MergedTreeValueExt as _, TreeValue,
};
use jj_lib::commit::Commit;
use jj_lib::config::ConfigGetResultExt as _;
use jj_lib::conflict_labels::ConflictLabels;
use jj_lib::conflicts::{resolve_file_executable, update_from_content};
use jj_lib::merge::Merge;
use jj_lib::merged_tree::MergedTree;
use jj_lib::merged_tree_builder::MergedTreeBuilder;
use jj_lib::object_id::ObjectId as _;
use jj_lib::op_heads_store::{OpHeadsStore, OpHeadsStoreLock};
use jj_lib::op_store::OperationId;
use jj_lib::repo::{MutableRepo, ReadonlyRepo, Repo};
use jj_lib::repo_path::{RepoPath, RepoPathBuf};
use jj_lib::revset::RevsetAliasesMap;
use jj_lib::settings::UserSettings;
use pollster::FutureExt as _;
use vcs::{ChangeInfo, Divergence, VcsError};

use crate::{JjError, JjRepository, Revsets, backend, colocated_git, config, sync_git};
use jj_lib::workspace::WorkingCopyFreshness;

/// jj's default revset aliases, as jj's own config sets them. The user's `revset-aliases` replace any of them.
/// `fixtures/oracle/jj-cli-aliases.json` holds jj's set.
pub const DEFAULT_ALIASES: &[(&str, &str)] = &[
    (
        "trunk()",
        r#"latest(
            remote_bookmarks(exact:"main", exact:"origin") |
            remote_bookmarks(exact:"master", exact:"origin") |
            remote_bookmarks(exact:"trunk", exact:"origin") |
            remote_bookmarks(exact:"main", exact:"upstream") |
            remote_bookmarks(exact:"master", exact:"upstream") |
            remote_bookmarks(exact:"trunk", exact:"upstream") |
            root()
        )"#,
    ),
    (
        "builtin_immutable_heads()",
        "trunk() | tags() | untracked_remote_bookmarks() | untracked_remote_tags()",
    ),
    ("immutable_heads()", "builtin_immutable_heads()"),
    ("builtin_log()", "present(@) | ancestors(immutable_heads().., 2) | trunk()"),
    ("immutable()", "::(immutable_heads() | root())"),
    ("mutable()", "~immutable()"),
    ("visible()", "::visible_heads()"),
    ("hidden()", "~visible()"),
];
/// The config table that holds the user's revset aliases.
const ALIASES_TABLE: &str = "revset-aliases";
/// The settings that name the commits among which jj looks up an ID prefix first, the first
/// one set, and jj's default of the second.
const SCOPE_SETTINGS: [[&str; 2]; 2] = [["revsets", "short-prefixes"], ["revsets", "log"]];
const DEFAULT_SCOPE: &str = "builtin_log()";
/// `stack` without a revset: every commit jj would let the user resolve in.
pub const DEFAULT_STACK: &str = "conflicts() & mutable()";

/// A conflicted commit, as `stack` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackCommit {
    /// The commit's full ID.
    pub id: vcs::CommitId,
    /// The change's full ID, in jj's reverse hex.
    pub change_id: String,
    pub change: ChangeInfo,
    /// Set while two or more visible commits have the change ID.
    pub divergence: Option<Divergence>,
    /// Whether jj hides the commit, as after a rewrite. A revset can name it by its commit ID.
    pub hidden: bool,
    /// The whole description, as jj stores it.
    pub description: String,
    /// The committer's time, which `jj log` shows.
    pub time: vcs::Timestamp,
    /// The workspace's working-copy commit: jj's `@`.
    pub working_copy: bool,
    /// The conflicted paths, in path order.
    pub paths: Vec<StackPath>,
}

/// A conflicted path of a [`StackCommit`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackPath {
    pub path: Utf8PathBuf,
    pub origin: Origin,
    /// The short ID of the commit where an inherited conflict arises, listed or not. A
    /// divergent copy has its number. A hidden commit has the start of its change ID, then its
    /// commit ID. None for a conflict that arises here, and for one that comes from several
    /// commits.
    pub arises: Option<String>,
    /// The commit holds the path as a parent holds it: the conflict is the parent's alone,
    /// and resolving it there resolves it here.
    pub untouched: bool,
}

impl StackPath {
    /// A parent holds a conflict at the same path: the conflict came with the parent.
    #[must_use]
    pub fn inherited(&self) -> bool {
        self.origin != Origin::Here
    }
}

/// Where a listed path's conflict arises.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// In this commit: no parent holds a conflict at the path.
    Here,
    /// In this listed ancestor, through a chain of listed commits that inherit it.
    Listed(vcs::CommitId),
    /// A parent holds the conflict, and no chain of listed commits leads to the one commit
    /// where it arises.
    Unlisted,
}

/// The parents that the conflict of a commit at one path comes from.
enum Sources<Id> {
    /// None: the conflict arises in the commit.
    Own,
    /// Each of these parents holds the whole conflict.
    Either(Vec<Id>),
    /// The conflict joins the conflicts of these parents.
    Joint(Vec<Id>),
}

impl<Id> Sources<Id> {
    /// The sources of the conflict `own`, from what each parent holds at its path. A parent
    /// with the same conflict is a source before all others.
    fn of(own: &MergedTreeValue, parents: impl IntoIterator<Item = (Id, MergedTreeValue)>) -> Self {
        let (same, other): (Vec<_>, Vec<_>) = parents
            .into_iter()
            .filter(|(_, held)| !held.is_resolved())
            .partition(|(_, held)| held == own);
        let ids = |held: Vec<(Id, MergedTreeValue)>| held.into_iter().map(|(id, _)| id).collect();
        match (same.is_empty(), other.len()) {
            (false, _) => Self::Either(ids(same)),
            (true, 0) => Self::Own,
            (true, 1) => Self::Either(ids(other)),
            (true, _) => Self::Joint(ids(other)),
        }
    }

    fn ids(&self) -> &[Id] {
        match self {
            Self::Own => &[],
            Self::Either(ids) | Self::Joint(ids) => ids,
        }
    }

    /// The one commit that the sources lead to, where `origin` gives the origin of a parent.
    /// Joint sources have one only when each of them leads to it.
    fn origin<O: PartialEq>(&self, origin: impl FnMut(&Id) -> Option<O>) -> Option<O> {
        match self {
            Self::Own => None,
            Self::Either(ids) => ids.iter().find_map(origin),
            Self::Joint(ids) => {
                let mut origins = ids.iter().map(origin);
                let first = origins.next()??;
                origins.all(|other| other.as_ref() == Some(&first)).then_some(first)
            }
        }
    }
}

/// Link each inherited path of `commits`, children first, to the listed commit its
/// conflict arises in. `sources[i][p]` holds the sources of path `p` of `commits[i]`. Every
/// inherited path starts as [`Origin::Unlisted`].
fn link_origins(commits: &mut [StackCommit], sources: &[Vec<Sources<vcs::CommitId>>]) {
    let index: HashMap<vcs::CommitId, usize> =
        commits.iter().enumerate().map(|(ix, commit)| (commit.id.clone(), ix)).collect();
    // Parents follow their children, so each parent's origins are linked before a child's.
    for ix in (0..commits.len()).rev() {
        for p in 0..commits[ix].paths.len() {
            let path = &commits[ix].paths[p];
            if path.origin != Origin::Unlisted {
                continue;
            }
            let found = sources[ix][p].origin(|id| {
                let parent = index.get(id).copied().filter(|&parent| parent > ix)?;
                let held = commits[parent].paths.iter().find(|q| q.path == path.path)?;
                match &held.origin {
                    Origin::Here => Some(commits[parent].id.clone()),
                    Origin::Listed(origin) => Some(origin.clone()),
                    Origin::Unlisted => None,
                }
            });
            if let Some(origin) = found {
                commits[ix].paths[p].origin = Origin::Listed(origin);
            }
        }
    }
}

/// The characters of the change ID before the commit ID of a hidden commit. A longer unique
/// prefix shows whole.
const BRIEF_CHANGE_ID: usize = 4;

/// The commits where inherited conflicts arise, and their names. It holds what it finds, so a
/// stack of commits that inherit one conflict reads the sources of each parent one time.
#[derive(Default)]
struct OriginNames {
    origins: HashMap<(CommitId, Utf8PathBuf), Option<CommitId>>,
    names: HashMap<CommitId, String>,
}

impl OriginNames {
    /// The one commit where the conflict of `commit` at `path` arises, at the end of the
    /// sources of each commit. None when the conflict comes from several commits.
    fn arises_in(
        &mut self,
        repo: &dyn Repo,
        commit: &CommitId,
        path: &Utf8Path,
    ) -> Result<Option<CommitId>, VcsError> {
        let key = |id: &CommitId| (id.clone(), path.to_owned());
        if let Some(origin) = self.origins.get(&key(commit)) {
            return Ok(origin.clone());
        }
        // Parents go on top of their child, so the origins of all parents come before its own.
        let mut pending = vec![(commit.clone(), sources_at(repo, commit, path)?)];
        while let Some((id, sources)) = pending.pop() {
            let unread = sources.ids().iter().find(|id| !self.origins.contains_key(&key(id)));
            if let Some(parent) = unread.cloned() {
                let above = sources_at(repo, &parent, path)?;
                pending.extend([(id, sources), (parent, above)]);
                continue;
            }
            let origin = match &sources {
                Sources::Own => Some(id.clone()),
                Sources::Either(_) | Sources::Joint(_) => {
                    sources.origin(|parent| self.origins.get(&key(parent)).cloned().flatten())
                }
            };
            self.origins.insert(key(&id), origin);
        }
        Ok(self.origins.get(&key(commit)).cloned().flatten())
    }

    /// The short ID that names commit `id`: its change ID, with the number of a divergent copy,
    /// or the start of the change ID and the commit ID when jj hides it.
    fn name(&mut self, repo: &JjRepository, id: CommitId) -> Result<String, VcsError> {
        if let Some(name) = self.names.get(&id) {
            return Ok(name.clone());
        }
        let commit = repo.repo.store().get_commit(&id).map_err(backend("reading a commit"))?;
        let visible = visible_offsets(repo.repo.as_ref(), commit.change_id())?;
        let change = repo.change_info(&commit)?;
        let name = if is_hidden(&visible, &commit) {
            let short = change.id(vcs::IdKind::Change);
            let kept = change.unique.change.unwrap_or_default().max(BRIEF_CHANGE_ID);
            format!("{} {}", short.get(..kept).unwrap_or(short), change.commit)
        } else {
            let short = change.id(vcs::IdKind::Change);
            match divergence_among(&visible, &commit) {
                Some(Divergence::Copy(number)) => format!("{short}/{number}"),
                Some(Divergence::Hidden) | None => short.to_owned(),
            }
        };
        self.names.insert(id, name.clone());
        Ok(name)
    }
}

/// The sources of the conflict that commit `id` holds at `path`.
fn sources_at(
    repo: &dyn Repo,
    id: &CommitId,
    path: &Utf8Path,
) -> Result<Sources<CommitId>, VcsError> {
    let read = |id: &CommitId| {
        let commit = repo.store().get_commit(id).map_err(backend("reading a parent commit"))?;
        let held = value_at(&commit, path)?;
        Ok::<_, VcsError>((commit, held))
    };
    let (commit, own) = read(id)?;
    let parents = commit
        .parent_ids()
        .iter()
        .map(|parent| Ok((parent.clone(), read(parent)?.1)))
        .collect::<Result<Vec<_>, VcsError>>()?;
    Ok(Sources::of(&own, parents))
}

/// What a rewrite did, or would do on a dry run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewrite {
    /// The commit rewritten, as it was.
    pub target: ChangeInfo,
    /// The rewrite left its path resolved in the commit; without a path, the whole commit.
    pub resolved: bool,
    /// The number of sides the path's conflict has after the rewrite, simplified: 1 when it
    /// is resolved. None for a rewrite of no one path.
    pub sides: Option<usize>,
    /// Each other commit the rewrite rewrote or rebased, parents first: the commits
    /// `absorb` moves hunks into, and the descendants.
    pub rewritten: Vec<CommitEffect>,
    /// The rewrite is written: false on a dry run.
    pub written: bool,
    /// The target's commit once the rewrite is done: the commit a later write into the
    /// change holds its conflict against ([`JjRepository::write_conflict_since`]). The
    /// target itself when the rewrite changed nothing. None on a dry run, and when the
    /// rewrite abandoned the target.
    pub latest: Option<vcs::CommitId>,
    /// The operation is written but the working copy could not be checked out to it:
    /// `jj workspace update-stale` updates it.
    pub stale: bool,
    /// The full ID of the operation the rewrite read the repository at, after its snapshot.
    /// A write bound to a preview's report ([`JjRepository::write_conflict_at`]) goes in
    /// only while the repository is still there.
    pub operation: String,
}

/// Whether a working copy needed an update ([`JjRepository::update_stale_working_copy`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    /// It was up to date: nothing changed.
    Fresh,
    /// It was stale, and now holds the head operation's working-copy commit.
    Updated,
}

impl JjRepository {
    /// Update a stale working copy, as `jj workspace update-stale` does (jj-cli 0.48
    /// `recover_stale_working_copy`), when it holds no edit made since it went stale: in a
    /// colocated workspace move git's HEAD to the new working-copy commit's parents, then
    /// check that commit out at the head operation. The repository reads at that operation
    /// afterwards.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] holding [`JjError::EditedWhileStale`] when the files on disk
    /// differ from the stale working-copy commit, [`VcsError::StaleWorkspace`] when the
    /// working copy is at an operation beside the head or another process changed it, both
    /// before any write; [`VcsError::Backend`] when the repository or the working copy
    /// cannot be read or written.
    pub fn update_stale_working_copy(&mut self) -> Result<Freshness, VcsError> {
        let queue = self.access.write_queue.clone();
        let _turn = queue.as_ref().map(|queue| queue.wait(self.root.as_std_path()));
        let env = self.access.config.clone().unwrap_or_else(config::ConfigEnv::from_process);
        let config::JjConfig { mut workspace, snapshot, .. } =
            config::load(&env, self.root.as_std_path()).map_err(backend("reading jj's config"))?;
        let name = workspace.workspace_name().to_owned();
        let workspace_root = workspace.workspace_root().to_owned();
        let colocated = colocated_git(workspace.repo_loader().store(), &workspace_root).is_some();
        let _git_lock = colocated.then(|| crate::lock_git_import_export(&workspace)).transpose()?;
        let mut repo = crate::head_repo(&workspace)?;
        let wc_commit = |repo: &ReadonlyRepo| {
            let id = repo
                .view()
                .get_wc_commit_id(&name)
                .cloned()
                .ok_or_else(|| VcsError::NoWorkingCopy(self.root.clone()))?;
            repo.store().get_commit(&id).map_err(backend("reading @"))
        };
        let desired = wc_commit(&repo)?;
        let mut locked = workspace
            .start_working_copy_mutation()
            .block_on()
            .map_err(backend("locking the working copy"))?;
        match WorkingCopyFreshness::check_stale(locked.locked_wc(), &desired, &repo)
            .block_on()
            .map_err(backend("reading the working copy's operation"))?
        {
            WorkingCopyFreshness::Fresh | WorkingCopyFreshness::Updated(_) => {
                return Ok(Freshness::Fresh);
            }
            WorkingCopyFreshness::SiblingOperation => {
                return Err(VcsError::StaleWorkspace(self.root.clone()));
            }
            WorkingCopyFreshness::WorkingCopyStale => {}
        }
        let loader = repo.loader();
        let stale_op = loader
            .load_operation(locked.locked_wc().old_operation_id())
            .block_on()
            .map_err(backend("loading the working copy's operation"))?;
        let stale_repo =
            loader.load_at(&stale_op).block_on().map_err(backend("loading the repository"))?;
        let stale = wc_commit(&stale_repo)?;
        let stale_tree = stale.tree();
        // As jj: the stale commit must be the tree the working copy last recorded.
        if locked.locked_wc().old_tree().tree_ids_and_labels() != stale_tree.tree_ids_and_labels() {
            return Err(VcsError::StaleWorkspace(self.root.clone()));
        }
        let (on_disk, _) = locked
            .locked_wc()
            .snapshot(&snapshot.options())
            .block_on()
            .map_err(backend("snapshotting the working copy"))?;
        if on_disk.tree_ids_and_labels() != stale_tree.tree_ids_and_labels() {
            return Err(backend("updating the working copy")(JjError::EditedWhileStale));
        }
        if colocated {
            let mut tx = repo.start_transaction();
            tx.set_workspace_name(&name);
            jj_lib::git::reset_head(
                tx.repo_mut(),
                &name,
                &workspace_root,
                (Some(&stale), &desired),
            )
            .block_on()
            .map_err(backend("moving git's HEAD"))?;
            if tx.repo().has_changes() {
                repo = tx
                    .write("reset git head")
                    .block_on()
                    .map_err(backend("writing the operation"))?
                    .publish()
                    .block_on()
                    .map_err(backend("writing the operation"))?;
            }
        }
        locked
            .locked_wc()
            .check_out(&desired)
            .block_on()
            .map_err(backend("checking out the working copy"))?;
        locked
            .finish(repo.op_id().clone())
            .block_on()
            .map_err(backend("saving the working copy's state"))?;
        self.set_repo(repo);
        Ok(Freshness::Updated)
    }
}

/// How a conflict write goes: a dry run, a write, or a write bound to the operation a
/// preview read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode<'a> {
    DryRun,
    Write,
    WriteAt(&'a str),
}

/// One rewritten commit's conflicted paths before and after a rewrite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitEffect {
    /// The commit, as it was.
    pub change: ChangeInfo,
    /// The commit in its place, itself when the rewrite left it. None when the rewrite
    /// abandoned it. After a dry run, only the store holds this commit.
    pub now: Option<vcs::CommitId>,
    pub before: Vec<Utf8PathBuf>,
    pub after: Vec<Utf8PathBuf>,
}

impl CommitEffect {
    /// The paths in conflict now that were not before.
    #[must_use]
    pub fn gained(&self) -> Vec<&Utf8Path> {
        missing_from(&self.after, &self.before)
    }

    /// The paths in conflict before that are not now.
    #[must_use]
    pub fn gone(&self) -> Vec<&Utf8Path> {
        missing_from(&self.before, &self.after)
    }
}

fn missing_from<'a>(paths: &'a [Utf8PathBuf], others: &[Utf8PathBuf]) -> Vec<&'a Utf8Path> {
    paths.iter().filter(|path| !others.contains(path)).map(AsRef::as_ref).collect()
}

/// What a rewrite's closure changed: the commit the rewrite is about, as it was; the
/// commits it rewrote, as they were, none when nothing changed; and the operation's
/// description.
pub(crate) struct Mutated {
    pub target: Commit,
    /// The one path the rewrite is about, whose state the report gives; none for a rewrite
    /// of the whole commit.
    pub path: Option<RepoPathBuf>,
    pub roots: Vec<Commit>,
    /// The commits that the target's successor also replaces. The report leaves them out of
    /// the rewritten commits, as it does the target.
    pub replaced: Vec<Commit>,
    pub description: String,
}

impl Mutated {
    /// A rewrite whose target replaces no other commit.
    pub(crate) fn new(
        target: Commit,
        path: Option<RepoPathBuf>,
        roots: Vec<Commit>,
        description: String,
    ) -> Self {
        Self { target, path, roots, replaced: Vec::new(), description }
    }
}

impl JjRepository {
    /// The user's revset aliases over jj's defaults for `trunk()`, `immutable_heads()`,
    /// `immutable()` and `mutable()`, and the user's email for `mine()`.
    pub(crate) fn revsets(&self) -> Result<Revsets, VcsError> {
        let env = self.access.config.clone().unwrap_or_else(config::ConfigEnv::from_process);
        let loaded =
            config::load(&env, self.root.as_std_path()).map_err(backend("reading jj's config"))?;
        revsets_from(&loaded.settings)
    }

    /// The commits `revset` names that hold conflicts, children first, with the user's
    /// aliases, after a snapshot of the working copy, as a jj command takes. Default:
    /// [`DEFAULT_STACK`].
    ///
    /// # Errors
    ///
    /// [`VcsError::UnknownRevision`] and [`VcsError::AmbiguousRevision`] as for
    /// [`vcs::Repository::commits`]; the errors of a snapshot; and [`VcsError::Backend`] when
    /// the config or the history cannot be read.
    pub fn stack(&mut self, revset: Option<&str>) -> Result<Vec<StackCommit>, VcsError> {
        let revsets = self.revsets()?;
        vcs::Repository::snapshot(self)?;
        let working_copy = self.repo.view().get_wc_commit_id(&self.workspace).cloned();
        let conflicted: Vec<Commit> = self
            .evaluate_named(self.repo.as_ref(), revset.unwrap_or(DEFAULT_STACK), &revsets)?
            .into_iter()
            .filter(Commit::has_conflict)
            .collect();
        let (mut commits, sources): (Vec<_>, Vec<_>) = conflicted
            .iter()
            .map(|commit| {
                let visible = visible_offsets(self.repo.as_ref(), commit.change_id())?;
                let parents: Vec<Commit> = commit
                    .parent_ids()
                    .iter()
                    .map(|id| self.repo.store().get_commit(id))
                    .collect::<Result<_, _>>()
                    .map_err(backend("reading a parent commit"))?;
                let (paths, sources): (Vec<_>, Vec<_>) = conflicted_paths(commit)?
                    .into_iter()
                    .map(|path| {
                        let own = value_at(commit, &path)?;
                        let held = parents
                            .iter()
                            .map(|parent| {
                                Ok((crate::commit_id(parent.id()), value_at(parent, &path)?))
                            })
                            .collect::<Result<Vec<_>, VcsError>>()?;
                        let untouched = held.iter().any(|(_, held)| *held == own);
                        let sources = Sources::of(&own, held);
                        let origin = match sources {
                            Sources::Own => Origin::Here,
                            Sources::Either(_) | Sources::Joint(_) => Origin::Unlisted,
                        };
                        Ok((StackPath { path, origin, arises: None, untouched }, sources))
                    })
                    .collect::<Result<Vec<_>, VcsError>>()?
                    .into_iter()
                    .unzip();
                let listed = StackCommit {
                    id: crate::commit_id(commit.id()),
                    change_id: commit.change_id().reverse_hex(),
                    change: self.change_info(commit)?,
                    divergence: divergence_among(&visible, commit),
                    hidden: is_hidden(&visible, commit),
                    description: commit.description().to_owned(),
                    time: crate::timestamp(&commit.committer().timestamp),
                    working_copy: working_copy.as_ref() == Some(commit.id()),
                    paths,
                };
                Ok((listed, sources))
            })
            .collect::<Result<Vec<_>, VcsError>>()?
            .into_iter()
            .unzip();
        link_origins(&mut commits, &sources);
        let listed_ids: HashMap<vcs::CommitId, &CommitId> =
            conflicted.iter().map(|commit| (crate::commit_id(commit.id()), commit.id())).collect();
        let mut names = OriginNames::default();
        for (commit, listed) in conflicted.iter().zip(&mut commits) {
            for path in &mut listed.paths {
                let origin = match &path.origin {
                    Origin::Here => continue,
                    Origin::Listed(id) => listed_ids.get(id).copied(),
                    Origin::Unlisted => None,
                };
                let origin = match origin {
                    Some(origin) => Some(origin.clone()),
                    None => names.arises_in(self.repo.as_ref(), commit.id(), &path.path)?,
                };
                path.arises = origin.map(|origin| names.name(self, origin)).transpose()?;
            }
        }
        Ok(commits)
    }

    /// The one commit `revset` names, with the user's aliases, after a snapshot of the
    /// working copy, as a jj command resolves its revision.
    ///
    /// # Errors
    ///
    /// [`VcsError::UnknownRevision`] when `revset` names no commit and
    /// [`VcsError::AmbiguousRevision`] when it names several; the errors of a snapshot; and
    /// [`VcsError::Backend`] when the config or the history cannot be read.
    pub fn single_commit(&mut self, revset: &str) -> Result<vcs::CommitId, VcsError> {
        let revsets = self.revsets()?;
        vcs::Repository::snapshot(self)?;
        let commit = self.one_commit(self.repo.as_ref(), revset, &revsets)?;
        Ok(crate::commit_id(commit.id()))
    }

    /// The one commit `revset` names in `repo` with `revsets`.
    pub(crate) fn one_commit(
        &self,
        repo: &dyn Repo,
        revset: &str,
        revsets: &Revsets,
    ) -> Result<Commit, VcsError> {
        match <[Commit; 1]>::try_from(self.evaluate_named(repo, revset, revsets)?) {
            Ok([commit]) => Ok(commit),
            Err(found) if found.is_empty() => Err(VcsError::UnknownRevision(revset.to_owned())),
            Err(_) => Err(VcsError::AmbiguousRevision(revset.to_owned())),
        }
    }

    /// The one commit `revset` names, to rewrite: a visible commit.
    ///
    /// # Errors
    ///
    /// The errors of [`Self::one_commit`], and [`VcsError::Backend`] holding
    /// [`JjError::HiddenSource`] for a hidden commit.
    pub(crate) fn one_source(
        &self,
        repo: &dyn Repo,
        revset: &str,
        revsets: &Revsets,
    ) -> Result<Commit, VcsError> {
        let commit = self.one_commit(repo, revset, revsets)?;
        if visible_ids(repo, commit.change_id())?.contains(commit.id()) {
            Ok(commit)
        } else {
            Err(backend("reading the source")(JjError::HiddenSource(revset.to_owned())))
        }
    }

    /// The conflict at `path` in the commit `id`, as [`vcs::Repository::read_conflict`]
    /// reads the working copy's. None when the path is resolved there.
    ///
    /// # Errors
    ///
    /// [`VcsError::UnknownRevision`] when the repository holds no commit `id`, and the errors
    /// of [`vcs::Repository::read_conflict`].
    pub fn conflict_at(
        &self,
        id: &vcs::CommitId,
        path: &Utf8Path,
    ) -> Result<Option<vcs::Conflict>, VcsError> {
        self.conflict_in(&self.stored_commit(id)?, path)
    }

    /// The conflict each parent of the commit `id` holds at `path`, in parent order: none for
    /// a parent where the path is resolved.
    ///
    /// # Errors
    ///
    /// As [`JjRepository::conflict_at`].
    pub fn parent_conflicts_at(
        &self,
        id: &vcs::CommitId,
        path: &Utf8Path,
    ) -> Result<Vec<vcs::Conflict>, VcsError> {
        let commit = self.commit_by_id(id)?;
        let mut conflicts = Vec::with_capacity(commit.parent_ids().len());
        for parent in commit.parent_ids() {
            let parent =
                self.repo.store().get_commit(parent).map_err(backend("reading a parent commit"))?;
            conflicts.extend(self.conflict_in(&parent, path)?);
        }
        Ok(conflicts)
    }

    /// Write `content` as `path` in the commit `id`'s change, as `jj resolve -r` does: markers
    /// at least `marker_length` long that jj parses back stay a conflict, of fewer sides when
    /// the content resolves some. Content without text deletes the path where a side of the
    /// conflict does. The descendants rebase; a moved working copy is checked
    /// out. On a dry run nothing is written.
    ///
    /// # Errors
    ///
    /// [`VcsError::Immutable`] for a commit jj would not rewrite and
    /// [`VcsError::NotConflicted`] for a path resolved there, and [`VcsError::Backend`]
    /// holding [`JjError::ConflictChanged`] when the change's visible commit holds another
    /// conflict at the path than commit `id`, all before any write;
    /// [`VcsError::StaleWorkspace`] as for [`vcs::Repository::snapshot`]; and
    /// [`VcsError::Backend`] when the repository cannot be read or written.
    pub fn write_conflict(
        &mut self,
        id: &vcs::CommitId,
        path: &Utf8Path,
        content: &[u8],
        marker_length: usize,
        dry_run: bool,
    ) -> Result<Rewrite, VcsError> {
        self.write_conflict_since(id, id, path, content, marker_length, dry_run)
    }

    /// Write `content` as `path` into the change of commit `read`, as
    /// [`JjRepository::write_conflict`] does, after an earlier write left `held`: the
    /// markers parse against the conflict in `read`, and the change's visible commit must
    /// hold at `path` what `held` holds there. `held` is the [`Rewrite::latest`] of the
    /// earlier write, or `read` before any.
    ///
    /// # Errors
    ///
    /// As for [`JjRepository::write_conflict`], with [`JjError::ConflictChanged`] when the
    /// change's visible commit holds another value at `path` than `held`.
    pub fn write_conflict_since(
        &mut self,
        read: &vcs::CommitId,
        held: &vcs::CommitId,
        path: &Utf8Path,
        content: &[u8],
        marker_length: usize,
        dry_run: bool,
    ) -> Result<Rewrite, VcsError> {
        let mode = if dry_run { Mode::DryRun } else { Mode::Write };
        self.write_conflict_in(read, held, path, content, marker_length, mode)
    }

    /// Write `content` as [`JjRepository::write_conflict_since`] does, bound to a preview:
    /// only while the repository is still at `previewed`, the [`Rewrite::operation`] of that
    /// dry run, so the write changes the commits the preview named.
    ///
    /// # Errors
    ///
    /// As for [`JjRepository::write_conflict_since`], with [`JjError::ChangedSincePreview`]
    /// when the repository has moved past `previewed`, and [`JjError::UnknownOperation`]
    /// when jj cannot resolve it, both before any write.
    pub fn write_conflict_at(
        &mut self,
        read: &vcs::CommitId,
        held: &vcs::CommitId,
        path: &Utf8Path,
        content: &[u8],
        marker_length: usize,
        previewed: &str,
    ) -> Result<Rewrite, VcsError> {
        self.write_conflict_in(read, held, path, content, marker_length, Mode::WriteAt(previewed))
    }

    fn write_conflict_in(
        &mut self,
        read: &vcs::CommitId,
        held: &vcs::CommitId,
        path: &Utf8Path,
        content: &[u8],
        marker_length: usize,
        mode: Mode<'_>,
    ) -> Result<Rewrite, VcsError> {
        let repo_path = RepoPathBuf::from_relative_path(path)
            .map_err(|_| VcsError::OutsideRepository(path.to_owned()))?;
        let named = self.commit_by_id(read)?;
        let held = self.commit_by_id(held)?;
        let revsets = self.revsets()?;
        self.check_mutable(std::slice::from_ref(&held), &revsets)?;
        self.rewrite(&revsets, mode == Mode::DryRun, |this, repo| {
            if let Mode::WriteAt(previewed) = mode {
                this.check_at_operation(
                    previewed,
                    "checking the preview's operation",
                    JjError::ChangedSincePreview,
                )?;
            }
            let commit = current(repo, &held)?;
            let value = this.held_conflict(&named, &held, &commit, &repo_path, path)?;
            let new_value = parse_back(repo.store(), &repo_path, &value, content, marker_length)?;
            let mut builder =
                MergedTreeBuilder::new(widened(commit.tree(), &named.tree(), &new_value));
            builder
                .set_or_remove_merge(repo_path.clone(), new_value)
                .map_err(backend("writing the resolved path"))?;
            let tree = builder.write_tree().block_on().map_err(backend("writing a tree"))?;
            let change = this.change_info(&commit)?;
            let description =
                format!("resolve {path} in {} in triad", change.id(vcs::IdKind::Change));
            // Markers that read back as the conflict jj holds leave the commit as it is.
            if tree.tree_ids_and_labels() == commit.tree().tree_ids_and_labels() {
                return Ok(Mutated::new(commit, Some(repo_path), Vec::new(), description));
            }
            repo.rewrite_commit(&commit)
                .block_on()
                .set_tree(tree)
                .write()
                .block_on()
                .map_err(backend("rewriting the commit"))?;
            let roots = vec![commit.clone()];
            Ok(Mutated::new(commit, Some(repo_path), roots, description))
        })
    }

    /// The conflict at `path` in `read`, when `current`, the visible commit of the change,
    /// holds there what `held` holds: the same value as jj simplifies both, with the
    /// executable bit a resolved file would take. `held` is `read` before any write by
    /// triad, else the commit triad's last write left.
    ///
    /// # Errors
    ///
    /// [`VcsError::NotConflicted`] when `read` holds no conflict at `path`, and
    /// [`VcsError::Backend`] holding [`JjError::ConflictChanged`] when `current` holds
    /// another value there than `held`.
    pub(crate) fn held_conflict(
        &self,
        read: &Commit,
        held: &Commit,
        current: &Commit,
        repo_path: &RepoPath,
        path: &Utf8Path,
    ) -> Result<MergedTreeValue, VcsError> {
        let value_in = |commit: &Commit| {
            commit
                .tree()
                .path_value(repo_path)
                .block_on()
                .map_err(backend("finding a path in a tree"))
        };
        let was = value_in(read)?;
        if was.is_resolved() {
            return Err(VcsError::NotConflicted { path: path.to_owned(), rev: read.id().hex() });
        }
        let expected = value_in(held)?;
        let now = value_in(current)?;
        // The simplified terms, and the bit a resolved file takes from every term: a term
        // that cancels by content still counts toward it.
        let key = |value: &MergedTreeValue, commit: &Commit| {
            let bit = value.to_executable_merge().map(|bits| resolve_file_executable(&bits));
            (simplified(value, commit.tree().labels()).0, bit)
        };
        if key(&expected, held) != key(&now, current) {
            let change = self.change_info(current)?;
            return Err(backend("writing into the commit")(JjError::ConflictChanged {
                path: path.to_owned(),
                change: change.id(vcs::IdKind::Change).to_owned(),
            }));
        }
        // Before triad writes, the change's own terms, as `jj resolve -r` reads them. After,
        // the terms triad read, which its markers follow.
        Ok(if read.id() == held.id() { now } else { was })
    }

    /// The commits that no rewrite changes, as a revset.
    fn protected(&self) -> &'static str {
        if self.access.ignores_immutable { "root()" } else { "immutable()" }
    }

    /// The commits that a rewrite can change, as a revset.
    pub(crate) fn rewritable(&self) -> &'static str {
        if self.access.ignores_immutable { "~root()" } else { "mutable()" }
    }

    /// Refuse a write to any of `commits` that jj's `immutable()` holds, with the user's
    /// `revsets`. With [`crate::Access::ignores_immutable`], only the root commit is refused.
    pub(crate) fn check_mutable(
        &self,
        commits: &[Commit],
        revsets: &Revsets,
    ) -> Result<(), VcsError> {
        if commits.is_empty() {
            return Ok(());
        }
        let ids: Vec<String> = commits.iter().map(|commit| commit.id().hex()).collect();
        let expr = format!("({}) & {}", ids.join(" | "), self.protected());
        let immutable = self.evaluate(self.repo.as_ref(), &expr, revsets)?;
        match immutable.first() {
            Some(commit) => Err(VcsError::Immutable(
                self.change_info(commit)?.id(vcs::IdKind::Commit).to_owned(),
            )),
            None => Ok(()),
        }
    }

    /// The roots of `mutated` and their descendants in `repo`, except its target and the
    /// commits it replaces, parents first, each with its conflicted paths.
    fn affected(
        &self,
        repo: &dyn jj_lib::repo::Repo,
        Mutated { target, roots, replaced, .. }: &Mutated,
    ) -> Result<Vec<(Commit, Vec<Utf8PathBuf>)>, VcsError> {
        if roots.is_empty() {
            return Ok(Vec::new());
        }
        let union = |commits: &mut dyn Iterator<Item = &Commit>| {
            commits.map(|commit| commit.id().hex()).collect::<Vec<_>>().join(" | ")
        };
        let expr = format!(
            "descendants({}) ~ ({})",
            union(&mut roots.iter()),
            union(&mut std::iter::once(target).chain(replaced))
        );
        let mut found = self.evaluate(repo, &expr, &Revsets::default())?;
        found.reverse();
        found
            .into_iter()
            .map(|commit| conflicted_paths(&commit).map(|paths| (commit, paths)))
            .collect()
    }

    /// Snapshot the working copy, rewrite through `mutate` in one transaction, rebase the
    /// descendants, and unless `dry_run` commit the operation and check out a moved working
    /// copy. `mutate` sees the repository after the snapshot and names the commits it
    /// rewrote, which must be mutable under `revsets`. In a colocated workspace jj's git
    /// import and export lock is held from before the snapshot loads the head operation
    /// until the checkout, as jj-cli holds it, so no jj command commits between the load and
    /// the write. The turn of the write queue is held for the same time and comes before the
    /// lock. In each layout, an operation that another program publishes after the load
    /// stops the write with [`JjError::ChangedDuringWrite`].
    pub(crate) fn rewrite(
        &mut self,
        revsets: &Revsets,
        dry_run: bool,
        mutate: impl FnOnce(&Self, &mut MutableRepo) -> Result<Mutated, VcsError>,
    ) -> Result<Rewrite, VcsError> {
        let mutate = |this: &Self, repo: &mut MutableRepo| Ok((mutate(this, repo)?, ()));
        self.rewrite_with(revsets, dry_run, mutate).map(|(rewrite, ())| rewrite)
    }

    /// [`JjRepository::rewrite`], which also gives back what `mutate` found.
    pub(crate) fn rewrite_with<T>(
        &mut self,
        revsets: &Revsets,
        dry_run: bool,
        mutate: impl FnOnce(&Self, &mut MutableRepo) -> Result<(Mutated, T), VcsError>,
    ) -> Result<(Rewrite, T), VcsError> {
        let queue = self.access.write_queue.clone();
        let _turn = queue.as_ref().map(|queue| queue.wait(self.root.as_std_path()));
        let env = self.access.config.clone().unwrap_or_else(config::ConfigEnv::from_process);
        let config::JjConfig { mut workspace, .. } =
            config::load(&env, self.root.as_std_path()).map_err(backend("reading jj's config"))?;
        let colocated =
            colocated_git(workspace.repo_loader().store(), workspace.workspace_root()).is_some();
        let git_lock = colocated.then(|| crate::lock_git_import_export(&workspace)).transpose()?;
        self.snapshot_in_turn(crate::SNAPSHOT_DESCRIPTION, true, None, git_lock.as_ref())?;
        // One store for the whole rewrite: the checkout compares trees by their store.
        self.set_repo(crate::head_repo(&workspace)?);
        let repo = std::sync::Arc::clone(&self.repo);
        let operation = repo.op_id().hex();
        let old_wc = self.working_copy_commit()?;
        let mut tx = repo.start_transaction();
        tx.set_workspace_name(&self.workspace);
        let (mutated, found) = mutate(self, tx.repo_mut())?;
        self.check_mutable(&mutated.roots, revsets)?;
        let before = self.affected(repo.as_ref(), &mutated)?;
        tx.repo_mut()
            .rebase_descendants()
            .block_on()
            .map_err(backend("rebasing the descendants"))?;
        let written = !dry_run && tx.repo().has_changes();
        // The lock is held from here until the operation is published, so git's refs and
        // the operation heads change only when no other operation came first.
        let heads = std::sync::Arc::clone(repo.loader().op_heads_store());
        let head_lock = written.then(|| lock_head(heads.as_ref(), repo.op_id())).transpose()?;
        let new_wc = if written {
            let new_wc_id = tx
                .repo()
                .view()
                .get_wc_commit_id(&self.workspace)
                .cloned()
                .ok_or_else(|| VcsError::NoWorkingCopy(self.root.clone()))?;
            let new_wc = (new_wc_id != *old_wc.id())
                .then(|| tx.repo().store().get_commit(&new_wc_id))
                .transpose()
                .map_err(backend("reading @"))?;
            if colocated {
                sync_git(
                    tx.repo_mut(),
                    workspace.workspace_name(),
                    workspace.workspace_root(),
                    Some(&old_wc),
                    new_wc.as_ref(),
                )?;
            }
            new_wc
        } else {
            None
        };
        // The report follows each commit through the predecessors the operation records, so
        // each copy of a divergent change maps to its own rewrite. A dry run writes the
        // operation without publishing it, as it writes the commits.
        let after = if tx.repo().has_changes() {
            let unpublished = tx
                .write(mutated.description)
                .block_on()
                .map_err(backend("writing the operation"))?;
            if written {
                // `UnpublishedOperation::publish` takes the lock itself.
                let operation = unpublished.operation();
                heads
                    .update_op_heads(operation.parent_ids(), operation.id())
                    .block_on()
                    .map_err(backend("writing the operation"))?;
            }
            unpublished.leave_unpublished()
        } else {
            std::sync::Arc::clone(&repo)
        };
        drop(head_lock);
        let now = successor(&after, &mutated.target)?;
        let latest =
            now.as_ref().filter(|_| !dry_run).map(|now| vcs::CommitId::new(now.id().hex()));
        let (resolved, sides) = conflict_left(now.as_ref(), mutated.path.as_deref())?;
        let target = self.change_info(&mutated.target)?;
        let rewritten = self.effects(before, &after)?;
        let report = |stale| Rewrite {
            target,
            resolved,
            sides,
            rewritten,
            written,
            latest,
            stale,
            operation,
        };
        if !written {
            return Ok((report(false), found));
        }
        // The operation is published: a failed checkout leaves the rewrite in place, and
        // the working copy stale until `jj workspace update-stale`.
        let stale = new_wc.as_ref().is_some_and(|new_wc| {
            workspace
                .check_out(after.op_id().clone(), Some(&old_wc.tree()), new_wc)
                .block_on()
                .inspect_err(|error| {
                    tracing::warn!(%error, "the rewrite is written; the working copy is stale");
                })
                .is_err()
        });
        self.set_repo(after);
        Ok((report(stale), found))
    }
}

/// Lock the operation heads while `loaded` is the only one.
fn lock_head<'a>(
    heads: &'a dyn OpHeadsStore,
    loaded: &OperationId,
) -> Result<Box<dyn OpHeadsStoreLock + 'a>, VcsError> {
    const DOING: &str = "checking the operation heads";
    let lock = heads.lock().block_on().map_err(backend(DOING))?;
    let now = heads.get_op_heads().block_on().map_err(backend(DOING))?;
    if now == [loaded.clone()] {
        Ok(lock)
    } else {
        Err(backend(DOING)(JjError::ChangedDuringWrite))
    }
}

/// Whether `now` holds no conflict, at `path` or, without one, in the whole tree, and the
/// number of its sides at `path`.
fn conflict_left(
    now: Option<&Commit>,
    path: Option<&RepoPath>,
) -> Result<(bool, Option<usize>), VcsError> {
    // `absorb` abandons a working-copy commit it empties; an abandoned commit holds no
    // conflict.
    let Some(now) = now else { return Ok((true, None)) };
    let sides = path
        .map(|path| {
            now.tree()
                .path_value(path)
                .block_on()
                .map(|value| value.simplify().num_sides())
                .map_err(backend("finding a path in a tree"))
        })
        .transpose()?;
    Ok((sides.map_or(!now.has_conflict(), |sides| sides == 1), sides))
}

impl JjRepository {
    /// Each commit of `before`, with its conflicted paths then, beside its successor's in
    /// `after`; none for a commit the rewrite abandoned.
    fn effects(
        &self,
        before: Vec<(Commit, Vec<Utf8PathBuf>)>,
        after: &ReadonlyRepo,
    ) -> Result<Vec<CommitEffect>, VcsError> {
        before
            .into_iter()
            .map(|(commit, before)| {
                let now = successor(after, &commit)?;
                let after = now.as_ref().map(conflicted_paths).transpose()?.unwrap_or_default();
                let now = now.map(|now| crate::commit_id(now.id()));
                Ok(CommitEffect { change: self.change_info(&commit)?, now, before, after })
            })
            .collect()
    }
}

/// The user's revset aliases in `settings` over jj's defaults, and the user's email for
/// `mine()`.
pub(crate) fn revsets_from(settings: &UserSettings) -> Result<Revsets, VcsError> {
    let config = settings.config();
    let mut aliases = RevsetAliasesMap::new();
    for &(decl, defn) in DEFAULT_ALIASES {
        aliases.insert(decl, defn, None).map_err(backend("declaring a revset alias"))?;
    }
    for decl in config.table_keys(ALIASES_TABLE) {
        let defn: String =
            config.get([ALIASES_TABLE, decl]).map_err(backend("reading a revset alias"))?;
        aliases.insert(decl, defn, None).map_err(backend("declaring a revset alias"))?;
    }
    let mut short_prefixes = None;
    for name in SCOPE_SETTINGS {
        if short_prefixes.is_none() {
            short_prefixes = config
                .get::<String>(name)
                .optional()
                .map_err(backend("reading revsets.short-prefixes"))?;
        }
    }
    Ok(Revsets {
        aliases,
        user_email: settings.user_email().to_owned(),
        short_prefixes: short_prefixes.unwrap_or_else(|| DEFAULT_SCOPE.to_owned()),
    })
}

/// The visible commits of `change_id` in `repo`.
pub(crate) fn visible_ids(
    repo: &dyn Repo,
    change_id: &ChangeId,
) -> Result<Vec<CommitId>, VcsError> {
    Ok(visible_offsets(repo, change_id)?.into_iter().map(|(_, id)| id).collect())
}

/// The visible commits of `change_id` in `repo`, each after the number that jj gives it, as in
/// `CHANGE/0`. The numbers go up, and a hidden commit can take one.
pub(crate) fn visible_offsets(
    repo: &dyn Repo,
    change_id: &ChangeId,
) -> Result<Vec<(usize, CommitId)>, VcsError> {
    let targets =
        repo.resolve_change_id(change_id).block_on().map_err(backend("looking up a change"))?;
    Ok(targets.map_or_default(|targets| {
        targets.visible_with_offsets().map(|(offset, id)| (offset, id.clone())).collect()
    }))
}

/// How `commit` is told from the other visible commits of its change in `repo`. None when the
/// change has fewer than two.
pub(crate) fn divergence(repo: &dyn Repo, commit: &Commit) -> Result<Option<Divergence>, VcsError> {
    Ok(divergence_among(&visible_offsets(repo, commit.change_id())?, commit))
}

/// As [`divergence`], from the [`visible_offsets`] of the change of `commit`.
pub(crate) fn divergence_among(
    visible: &[(usize, CommitId)],
    commit: &Commit,
) -> Option<Divergence> {
    (visible.len() > 1).then(|| {
        visible
            .iter()
            .find(|(_, id)| id == commit.id())
            .map_or(Divergence::Hidden, |&(number, _)| Divergence::Copy(number))
    })
}

/// Whether jj hides `commit`, from the [`visible_offsets`] of its change.
pub(crate) fn is_hidden(visible: &[(usize, CommitId)], commit: &Commit) -> bool {
    visible.iter().all(|(_, id)| id != commit.id())
}

/// The revset that names `source` after `rewrite`: its change ID, or its full commit ID while
/// the change is `divergent`. None when the rewrite abandoned it.
pub(crate) fn relist(source: &Commit, divergent: bool, rewrite: &Rewrite) -> Option<String> {
    match (&rewrite.latest, rewrite.written) {
        (None, true) => None,
        _ if !divergent => Some(source.change_id().reverse_hex()),
        (Some(latest), true) => Some(latest.as_str().to_owned()),
        (_, false) => Some(source.id().hex()),
    }
}

/// The commit `named` is in `repo`: itself while visible, else the one visible commit of its
/// change, as after a rewrite elsewhere.
///
/// # Errors
///
/// [`VcsError::UnknownRevision`] for an abandoned change, and
/// [`VcsError::AmbiguousRevision`] when `named` is hidden and its change is divergent.
pub(crate) fn current(repo: &dyn Repo, named: &Commit) -> Result<Commit, VcsError> {
    let ids = visible_ids(repo, named.change_id())?;
    let read = |id| repo.store().get_commit(id).map_err(backend("reading a commit"));
    // Read from `repo`'s store: a rewrite builds only on commits of its own store.
    if ids.contains(named.id()) {
        return read(named.id());
    }
    let change = || named.change_id().reverse_hex();
    match ids.as_slice() {
        [id] => read(id),
        [] => Err(VcsError::UnknownRevision(change())),
        _ => Err(VcsError::AmbiguousRevision(change())),
    }
}

/// `tree`, with as many sides as `value` when `tree` is resolved and `value` a conflict:
/// each side and base the same tree, labelled as `read`, the tree the conflict came from.
/// A save that brings back the conflict an earlier save resolved writes into it.
pub(crate) fn widened(tree: MergedTree, read: &MergedTree, value: &MergedTreeValue) -> MergedTree {
    match tree.tree_ids().as_resolved() {
        Some(id) if !value.is_resolved() => MergedTree::new(
            std::sync::Arc::clone(tree.store()),
            Merge::repeated(id.clone(), value.num_sides()),
            read.labels().clone(),
        ),
        _ => tree,
    }
}

/// What `old` became in the operation `repo` is at: itself while visible, else the visible
/// commit of its change that the operation rewrote it into, through the predecessors the
/// operation records; none when the operation abandoned it.
fn successor(repo: &ReadonlyRepo, old: &Commit) -> Result<Option<Commit>, VcsError> {
    let ids = visible_ids(repo, old.change_id())?;
    if ids.contains(old.id()) {
        return Ok(Some(old.clone()));
    }
    let operation = repo.operation();
    let rewritten_from_old = |id: &CommitId| {
        let mut pending = vec![id.clone()];
        let mut seen = HashSet::new();
        while let Some(id) = pending.pop() {
            if id == *old.id() {
                return true;
            }
            if seen.insert(id.clone())
                && let Some(predecessors) = operation.predecessors_for_commit(&id)
            {
                pending.extend(predecessors.iter().cloned());
            }
        }
        false
    };
    let found: Vec<&CommitId> = ids.iter().filter(|id| rewritten_from_old(id)).collect();
    match found.as_slice() {
        [] => Ok(None),
        [id] => repo.store().get_commit(id).map(Some).map_err(backend("reading a commit")),
        _ => Err(VcsError::AmbiguousRevision(old.change_id().reverse_hex())),
    }
}

/// `content` parsed back into `value`'s conflict, as jj does after a merge tool: markers jj
/// reads with the conflict's sides, simplified, keep their hunks conflicted, and content
/// without them resolves the path. Content without text takes a deleted side, unless a side
/// is a file of that content. Each term keeps its executable bit; a resolved file takes
/// the bit the terms agree on.
pub(crate) fn parse_back(
    store: &jj_lib::store::Store,
    path: &jj_lib::repo_path::RepoPath,
    value: &MergedTreeValue,
    content: &[u8],
    marker_length: usize,
) -> Result<MergedTreeValue, VcsError> {
    let not_a_file = || {
        backend("parsing the conflict back")(JjError::NotAFileConflict(
            path.as_internal_file_string().into(),
        ))
    };
    let file_ids = value.to_file_id_merge().ok_or_else(not_a_file)?;
    let executable = value.to_executable_merge().ok_or_else(not_a_file)?;
    let new_ids = update_from_content(&file_ids, store, path, content, marker_length)
        .block_on()
        .map_err(backend("parsing the conflict back"))?;
    match new_ids.into_resolved() {
        Ok(None) => Ok(Merge::absent()),
        Ok(Some(id))
            if is_without_text(content) && {
                let sides = file_ids.simplify();
                sides.adds().any(Option::is_none)
                    && !sides.adds().any(|side| side.as_ref() == Some(&id))
            } =>
        {
            Ok(Merge::absent())
        }
        Ok(Some(id)) => Ok(Merge::normal(TreeValue::File {
            id,
            executable: resolve_file_executable(&executable).unwrap_or_default(),
            copy_id: CopyId::placeholder(),
        })),
        // jj expands a parsed conflict back to the terms it was given.
        Err(ids) if ids.num_sides() == value.num_sides() => Ok(value.with_new_file_ids(&ids)),
        Err(ids) => Err(backend("parsing the conflict back")(JjError::SidesChanged {
            path: Utf8PathBuf::from(path.as_internal_file_string()),
            before: value.num_sides(),
            after: ids.num_sides(),
        })),
    }
}

/// Whether `content` is a file without a character: no byte, or only a byte order mark.
fn is_without_text(content: &[u8]) -> bool {
    const UTF_8_MARK: &[u8] = b"\xEF\xBB\xBF";
    const UTF_16_LE_MARK: &[u8] = b"\xFF\xFE";
    const UTF_16_BE_MARK: &[u8] = b"\xFE\xFF";
    [b"", UTF_8_MARK, UTF_16_LE_MARK, UTF_16_BE_MARK].contains(&content)
}

/// `value` as jj shows and parses it, with the labels of the terms that stay: simplified by
/// file contents, as `jj resolve` and `update_from_content` simplify a conflict of files. A
/// tree keeps every path at its own number of sides; a path that conflicts in fewer has
/// pairs of terms that cancel.
pub(crate) fn simplified(
    value: &MergedTreeValue,
    labels: &ConflictLabels,
) -> (MergedTreeValue, ConflictLabels) {
    let kept = kept_terms(value);
    let terms = value.as_slice();
    let names = labels.as_slice();
    let labels = if names.is_empty() {
        ConflictLabels::unlabeled()
    } else {
        ConflictLabels::from_vec(kept.iter().map(|&i| names[i].clone()).collect())
    };
    (kept.map(|&i| terms[i].clone()), labels)
}

/// The positions in `value` of the terms jj keeps when it simplifies the conflict by file
/// contents, in jj's order: side, base, side, … A tree's labels index the same positions.
fn kept_terms(value: &MergedTreeValue) -> Merge<usize> {
    let key = |term: &Option<TreeValue>| {
        term.as_ref().map(|term| match term {
            TreeValue::File { id, .. } => Ok(id.clone()),
            other => Err(other.clone()),
        })
    };
    let keys: Vec<_> = value.iter().map(key).collect();
    Merge::from_vec((0..keys.len()).collect::<Vec<usize>>()).simplify_by(|&i| &keys[i])
}

/// What `commit` holds at the conflicted path `path`, without the sides that cancel out. A tree
/// holds each path with the same number of sides, so a conflict in one file adds such sides to
/// the others.
pub(crate) fn value_at(commit: &Commit, path: &Utf8Path) -> Result<MergedTreeValue, VcsError> {
    let path = RepoPathBuf::from_internal_string(path.as_str())
        .map_err(backend("naming a conflicted path"))?;
    let value =
        commit.tree().path_value(&path).block_on().map_err(backend("finding a path in a tree"))?;
    Ok(value.simplify())
}

/// The conflicted paths of `commit`'s tree, in path order.
pub(crate) fn conflicted_paths(commit: &Commit) -> Result<Vec<Utf8PathBuf>, VcsError> {
    commit
        .tree()
        .conflicts()
        .map(|(path, value)| {
            value.map_err(backend("reading a conflict"))?;
            Ok(Utf8PathBuf::from(path.as_internal_file_string()))
        })
        .try_collect()
        .block_on()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_aliases_declare_and_name_mutable() {
        let mut aliases = RevsetAliasesMap::new();
        for &(decl, defn) in DEFAULT_ALIASES {
            assert!(aliases.insert(decl, defn, None).is_ok(), "{decl} declares");
        }
        assert!(aliases.function_names().any(|name| name == "mutable"));
        assert!(DEFAULT_STACK.contains("mutable()"));
    }

    fn id(name: &str) -> vcs::CommitId {
        vcs::CommitId::new(name.to_owned())
    }

    /// A listed commit `name` with `paths`, each inherited or not.
    fn listed(name: &str, paths: &[(&str, bool)]) -> StackCommit {
        StackCommit {
            id: id(name),
            change_id: name.to_owned(),
            change: ChangeInfo {
                commit: name.to_owned(),
                change_id: Some(name.to_owned()),
                full: vcs::FullIds::default(),
                summary: None,
                unique: vcs::UniquePrefixes::default(),
            },
            divergence: None,
            hidden: false,
            description: String::new(),
            time: vcs::Timestamp { seconds: 0, offset_seconds: 0 },
            working_copy: false,
            paths: paths
                .iter()
                .map(|&(path, inherited)| StackPath {
                    path: path.into(),
                    origin: if inherited { Origin::Unlisted } else { Origin::Here },
                    arises: None,
                    untouched: false,
                })
                .collect(),
        }
    }

    fn origins(commits: &[StackCommit]) -> Vec<Vec<Origin>> {
        commits.iter().map(|c| c.paths.iter().map(|p| p.origin.clone()).collect()).collect()
    }

    /// Link `commits`, where each of the `parents` of a commit holds its whole conflicts.
    fn link(commits: &mut [StackCommit], parents: &[&[&str]]) {
        let sources: Vec<Vec<_>> = commits
            .iter()
            .zip(parents)
            .map(|(commit, parents)| {
                let either = || Sources::Either(parents.iter().copied().map(id).collect());
                commit.paths.iter().map(|_| either()).collect()
            })
            .collect();
        link_origins(commits, &sources);
    }

    #[test]
    fn a_chain_of_inherited_paths_links_each_to_the_commit_it_arises_in() {
        // The stack window's screenshot: s1 conflicts in a.txt, s3 in b.txt, @ on top.
        let mut commits = [
            listed("wc", &[("a.txt", true), ("b.txt", true)]),
            listed("s3", &[("a.txt", true), ("b.txt", false)]),
            listed("s2", &[("a.txt", true)]),
            listed("s1", &[("a.txt", false)]),
        ];
        link(&mut commits, &[&["s3"], &["s2"], &["s1"], &["base"]]);
        let from = |name| Origin::Listed(id(name));
        assert_eq!(
            origins(&commits),
            [
                vec![from("s1"), from("s3")],
                vec![from("s1"), Origin::Here],
                vec![from("s1")],
                vec![Origin::Here],
            ]
        );
    }

    #[test]
    fn a_conflict_from_an_unlisted_parent_stays_unlisted() {
        let mut commits = [listed("child", &[("a.txt", true)]), listed("tip", &[])];
        link(&mut commits, &[&["immutable"], &["child"]]);
        assert_eq!(origins(&commits), [vec![Origin::Unlisted], vec![]]);
    }

    #[test]
    fn a_listed_parent_without_the_path_leads_nowhere() {
        // `child` inherits a.txt from its unlisted second parent; its listed first parent
        // conflicts only in b.txt.
        let mut commits = [
            listed("child", &[("a.txt", true), ("b.txt", true)]),
            listed("p", &[("b.txt", false)]),
        ];
        link(&mut commits, &[&["p", "outside"], &["base"]]);
        assert_eq!(
            origins(&commits),
            [vec![Origin::Unlisted, Origin::Listed(id("p"))], vec![Origin::Here]]
        );
    }

    #[test]
    fn a_merge_takes_its_first_parent_that_leads_to_a_listed_origin() {
        // `left` inherits a.txt from outside the list; `right` is where it arises.
        let mut commits = [
            listed("merge", &[("a.txt", true)]),
            listed("left", &[("a.txt", true)]),
            listed("right", &[("a.txt", false)]),
        ];
        link(&mut commits, &[&["left", "right"], &["outside"], &["base"]]);
        assert_eq!(
            origins(&commits),
            [vec![Origin::Listed(id("right"))], vec![Origin::Unlisted], vec![Origin::Here]]
        );
    }

    #[test]
    fn of_two_parents_that_lead_to_origins_the_first_wins() {
        let mut commits = [
            listed("merge", &[("a.txt", true)]),
            listed("left", &[("a.txt", false)]),
            listed("right", &[("a.txt", false)]),
        ];
        link(&mut commits, &[&["right", "left"], &["base"], &["base"]]);
        assert_eq!(origins(&commits)[0], [Origin::Listed(id("right"))]);
    }

    /// Tests that build jj repositories.
    mod jj {
        use super::*;
        use crate::testing::Fixture;

        #[test]
        fn a_jj_command_cannot_commit_between_a_rewrites_load_and_its_write() {
            // jj-cli takes the git import and export lock before it loads the head operation
            // and holds it until it commits. A command that finds the lock free while the
            // rewrite builds its transaction commits on the head the rewrite loaded.
            let fixture = Fixture::colocated();
            let base = fixture.commit("base", &[("a.txt", b"a\n")]);
            fixture.check_out(&[&base]);
            fixture.check_out_to_disk();
            let mut repo = fixture.open().with_config(config::ConfigEnv::default());
            let revsets = repo.revsets().expect("the revsets read");
            let lock = fixture.root().join(".jj/repo").join(crate::GIT_IMPORT_EXPORT_LOCK);
            repo.rewrite(&revsets, false, |this, tx| {
                if let Some(_held) =
                    jj_lib::lock::FileLock::try_lock(lock.into_std_path_buf()).expect("the lock")
                {
                    fixture.commit("concurrent", &[("b.txt", b"b\n")]);
                }
                let wc = this.working_copy_commit()?;
                tx.rewrite_commit(&wc)
                    .block_on()
                    .set_description("rewritten")
                    .write()
                    .block_on()
                    .map_err(backend("rewriting the commit"))?;
                Ok(Mutated::new(wc.clone(), None, vec![wc], "rewrite".to_owned()))
            })
            .expect("the rewrite is written");
            assert_eq!(fixture.op_heads().len(), 1);
        }

        #[test]
        fn an_operation_written_during_a_rewrite_stops_the_rewrite() {
            for fixture in [Fixture::colocated(), Fixture::internal()] {
                let base = fixture.commit("base", &[("a.txt", b"a\n")]);
                fixture.check_out(&[&base]);
                fixture.check_out_to_disk();
                let mut repo = fixture.open().with_config(config::ConfigEnv::default());
                let revsets = repo.revsets().expect("the revsets read");
                let mut concurrent = Vec::new();
                let refused = repo.rewrite(&revsets, false, |this, tx| {
                    let base = this.one_commit(tx, &base.commit, &revsets)?;
                    tx.rewrite_commit(&base)
                        .block_on()
                        .set_description("rewritten")
                        .write()
                        .block_on()
                        .map_err(backend("rewriting the commit"))?;
                    fixture.commit_on(&[], "concurrent", &[("b.txt", b"b\n")]);
                    concurrent = fixture.op_heads();
                    Ok(Mutated::new(base.clone(), None, vec![base], "rewrite".to_owned()))
                });
                let store = fixture.store();
                let Err(VcsError::Backend { source, .. }) = refused else {
                    panic!("{store:?}: {refused:?}")
                };
                assert!(
                    matches!(source.downcast_ref(), Some(JjError::ChangedDuringWrite)),
                    "{store:?}: {source}"
                );
                assert_eq!(fixture.op_heads(), concurrent, "{store:?}");
                // git's HEAD stays on the parent of `@`.
                let head = (store == crate::testing::Store::Colocated).then(|| base.commit.clone());
                assert_eq!(fixture.git_head(), head, "{store:?}");
            }
        }
    }
}
