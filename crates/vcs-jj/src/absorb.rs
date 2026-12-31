//! The routing of the changes of one source, `@` by default, that `absorb` and `split` share:
//! each hunk of the source against its parents, with the ancestor it goes into, moved there
//! on request. A whole path stays until a choice moves it into a commit that no later commit
//! changes it in. A hunk, or a whole path, can also go into a new commit between the source
//! and its parents (`DESIGN.md` §I4, §I8). `split` is a routing with no existing commits,
//! with each change in the source at the start.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;

use camino::Utf8PathBuf;
use futures::StreamExt as _;
use jj_lib::absorb::{AbsorbSource, absorb_hunks};
use jj_lib::annotate::FileAnnotator;
use jj_lib::backend::{CommitId, CopyId, MergedTreeValue, TreeValue};
use jj_lib::commit::Commit;
use jj_lib::diff::{ContentDiff, DiffHunkKind};
use jj_lib::files::try_merge;
use jj_lib::matchers::{EverythingMatcher, Matcher, PrefixMatcher};
use jj_lib::merge::Merge;
use jj_lib::merged_tree::MergedTree;
use jj_lib::merged_tree_builder::MergedTreeBuilder;
use jj_lib::object_id::ObjectId as _;
use jj_lib::repo::{MutableRepo, Repo};
use jj_lib::repo_path::{RepoPath, RepoPathBuf};
use pollster::FutureExt as _;
use vcs::{ChangeInfo, IdKind, VcsError};

use crate::listing::{self, ListedAt};
use crate::native::{Mutated, Rewrite};
use crate::{JjError, JjRepository, Revsets, Undoable, backend};
use merge_content::digest::Digest;
use vcs::split::{
    ChangeKind, LineCounter, LineTargets, LineTo, Placement, RangePair, SplitError, assign_lines,
    push_hunk,
};

/// The commits a hunk may go into without `--into`: the mutable ancestors of the working
/// copy's parents.
pub const DEFAULT_INTO: &str = "mutable()";

/// One change of the working-copy commit against its parents: a hunk of a file, or a whole
/// path that only a new commit takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbsorbHunk {
    /// The change's number, from 1, in path order then line order.
    pub number: usize,
    pub path: Utf8PathBuf,
    /// [`ChangeKind::Hunk`], or the kind of a whole path: added, a change of the executable
    /// bit, or a symbolic link or submodule on one side.
    pub kind: ChangeKind,
    /// For a hunk: the lines it replaces in the parents' file, from 0, end excluded.
    pub left: Option<Range<usize>>,
    /// For a hunk: the lines it holds in the working copy's file.
    pub right: Option<Range<usize>>,
    /// The commit it goes into, or why it stays in the working copy.
    pub goes: Goes,
    /// For a hunk: the lines it replaces, as the parents' file holds them.
    pub before: Vec<u8>,
    /// For a hunk: the lines it holds, as the working copy's file holds them.
    pub after: Vec<u8>,
    /// For a hunk: the lines that go into a new commit in place of the hunk's own choice.
    pub lines: Vec<LineTo>,
    /// For a whole path: the destinations that take it without a conflict, children first.
    /// None for a hunk.
    pub fits: Option<Vec<ChangeInfo>>,
}

impl AbsorbHunk {
    /// The existing commit it goes into; none when it stays or goes into a new commit.
    #[must_use]
    pub fn target(&self) -> Option<&ChangeInfo> {
        match &self.goes {
            Goes::Into(change) => Some(change),
            Goes::Stays(_) | Goes::New(_) => None,
        }
    }
}

/// Where a hunk goes: `C` names a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goes<C = ChangeInfo> {
    /// An existing commit.
    Into(C),
    /// New commit K, from 1.
    New(usize),
    Stays(Stay<C>),
}

/// Why a hunk stays in the working copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stay<C = ChangeInfo> {
    /// No one commit in `--into` last changed every line it replaces and holds the file: its
    /// lines come from several commits, from none, or from a commit outside `--into`; or it
    /// is an insertion where two commits' lines meet.
    NoCommit,
    /// The commit that wrote its lines would take it with a conflict, as `jj absorb` writes
    /// it (`DESIGN.md` §I4).
    WouldConflict(C),
    /// `--keep` chose it.
    Kept,
    /// It is a whole path. No annotation names a commit for it, so it goes only where a choice
    /// sends it.
    WholePath,
}

impl<C> Goes<C> {
    /// The same choice with each commit named by `name`.
    fn named<D, E>(self, mut name: impl FnMut(C) -> Result<D, E>) -> Result<Goes<D>, E> {
        Ok(match self {
            Self::Into(commit) => Goes::Into(name(commit)?),
            Self::New(commit) => Goes::New(commit),
            Self::Stays(Stay::NoCommit) => Goes::Stays(Stay::NoCommit),
            Self::Stays(Stay::WouldConflict(commit)) => {
                Goes::Stays(Stay::WouldConflict(name(commit)?))
            }
            Self::Stays(Stay::Kept) => Goes::Stays(Stay::Kept),
            Self::Stays(Stay::WholePath) => Goes::Stays(Stay::WholePath),
        })
    }
}

/// A commit a hunk may go into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    /// The commit's full ID.
    pub id: vcs::CommitId,
    pub change: ChangeInfo,
    /// Set while two or more visible commits have the change ID.
    pub divergence: Option<vcs::Divergence>,
}

/// A choice that overrides where a hunk goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HunkChoice {
    /// Send hunk `hunk` into the one commit `rev` names.
    Move { hunk: usize, rev: String },
    /// Keep hunk `hunk` in the working copy.
    Keep(usize),
    /// Send change `hunk` into new commit `commit`, both from 1.
    New { hunk: usize, commit: usize },
}

/// Where each change of a routing is before the choices apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Start {
    /// Each hunk is in the commit that wrote its lines, where one commit did. This reads the
    /// annotation of each changed file.
    #[default]
    Annotated,
    /// Each change is in the source, as [`Stay::Kept`]. No annotation is read.
    Source,
}

/// What an `absorb` call lists and writes.
#[derive(Debug, Clone, Copy, Default)]
pub struct AbsorbRequest<'a> {
    /// The paths to list; all without any.
    pub paths: &'a [Utf8PathBuf],
    /// The commits a hunk may go into; [`DEFAULT_INTO`] without one.
    pub into: Option<&'a str>,
    /// Choices that override where a change goes.
    pub choices: &'a [HunkChoice],
    /// The description of each new commit, commit 1 first.
    pub commits: &'a [String],
    /// Lines of hunks that go into new commits, after `choices`. A hunk with lines here
    /// stays or goes into a new commit.
    pub lines: &'a [LineTo],
    /// Where the new commits go: a chain under the source, or each on its parents.
    pub placement: Placement,
    /// The revset of the one commit to absorb from; `@` without one.
    pub from: Option<&'a str>,
    /// Where each change is before the choices apply.
    pub start: Start,
    pub apply: bool,
    /// The operation a listing read; the write refuses when the repository moved past it.
    pub listed_at: Option<&'a str>,
}

/// What `absorb` found, and on `--apply` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Absorbed {
    /// The full ID of the operation the hunks were read at, after the snapshot. `--apply`
    /// with choices names it, so the hunk numbers mean what the listing showed.
    pub operation: String,
    /// The token that `--listed-at` takes: the first [`crate::SHORT_ID`] characters of
    /// [`Absorbed::operation`] and a digest of the source and of its changes in order.
    pub listing: String,
    /// The full ID of the source whose changes the hunks are, after the snapshot: `@`, or the
    /// commit `--from` names.
    pub at: vcs::CommitId,
    /// The source is the working-copy commit.
    pub working_copy: bool,
    /// Set while two or more visible commits have the change ID of the source.
    pub divergence: Option<vcs::Divergence>,
    /// The parents of the source.
    pub parents: Vec<ChangeInfo>,
    pub hunks: Vec<AbsorbHunk>,
    /// The commits a hunk may go into: the mutable ancestors of the working copy's parents
    /// that `--into` names, children first.
    pub destinations: Vec<Destination>,
    /// Paths it cannot split into hunks, with the reason: a conflict on either side.
    pub skipped: Skipped,
    /// The new commits, commit 1 first; empty before a write.
    pub commits: Vec<ChangeInfo>,
    /// The full description of each new commit, in the order of [`Absorbed::commits`].
    pub messages: Vec<String>,
    /// The source has children, so `--parallel` refuses.
    pub has_children: bool,
    pub rewrite: Rewrite,
    /// The revset that names the source in a later call, after this call: its change ID, or
    /// its full commit ID while the change is divergent. None when the write abandoned the
    /// source.
    pub relist: Option<String>,
}

/// The operation an apply writes.
pub(crate) const DESCRIPTION: &str = "absorb in triad";

/// The revset of the commits a split may move changes into: none.
pub(crate) const NO_COMMITS: &str = "none()";

/// What a routing found: the report of the call, and the source as it read it.
pub(crate) struct Routed {
    pub(crate) absorbed: Absorbed,
    pub(crate) source: ChangeInfo,
}

/// `paths` as paths in the repository.
fn repo_paths(paths: &[Utf8PathBuf]) -> Result<Vec<RepoPathBuf>, VcsError> {
    paths
        .iter()
        .map(|path| {
            RepoPathBuf::from_relative_path(path)
                .map_err(|_| VcsError::OutsideRepository(path.clone()))
        })
        .collect()
}

/// The compacted annotation of the parents' text of `file` over `domain`: each commit with
/// the byte range of the lines it wrote.
fn annotate(
    repo: &MutableRepo,
    source: &Commit,
    file: &ChangedFile,
    domain: &std::sync::Arc<jj_lib::revset::ResolvedRevsetExpression>,
) -> Result<Vec<(CommitId, Range<usize>)>, VcsError> {
    let mut annotator = FileAnnotator::with_file_content(source, &file.path, file.left.clone());
    annotator.compute(repo, domain).block_on().map_err(backend("annotating a file"))?;
    // A line no commit in the domain wrote is the source's own when a commit outside the
    // domain sits between them: it has no commit to go into either.
    Ok(annotator
        .to_annotation()
        .compact_line_ranges()
        .filter_map(|(commit, range)| Some((commit.ok()?.id().clone(), range)))
        .filter(|(commit, _)| commit != source.id())
        .collect())
}

/// The paths under `paths`; every path without any.
fn matcher(paths: &[RepoPathBuf]) -> Box<dyn Matcher> {
    if paths.is_empty() { Box::new(EverythingMatcher) } else { Box::new(PrefixMatcher::new(paths)) }
}

/// The source of an absorb: its commit, whether it is `@` and divergent, and its parents.
struct Source {
    commit: Commit,
    working_copy: bool,
    divergence: Option<vcs::Divergence>,
    parents: Vec<ChangeInfo>,
}

/// Paths `absorb` cannot split, each with the reason.
type Skipped = Vec<(Utf8PathBuf, String)>;

/// A change with what it takes to write it.
struct Planned {
    path: RepoPathBuf,
    part: Part,
    goes: Goes<CommitId>,
    /// For a hunk with line choices: the new commit of each line, none for a line that stays.
    line_to: Option<LineTargets>,
    /// For a whole path: each destination it would conflict in, with the commit nearest to it
    /// that changes the path later.
    blocked: BTreeMap<CommitId, CommitId>,
}

impl Planned {
    /// Whether new commit `commit` takes a part of the change.
    fn feeds(&self, commit: usize) -> bool {
        match &self.line_to {
            Some(sides) => sides.iter().flatten().any(|to| *to == Some(commit)),
            None => self.goes == Goes::New(commit),
        }
    }

    /// Whether a new commit takes a part of the change.
    fn feeds_new(&self) -> bool {
        match &self.line_to {
            Some(sides) => sides.iter().flatten().any(Option::is_some),
            None => matches!(self.goes, Goes::New(_)),
        }
    }

    /// Whether the tree `taken` accepts holds line `line` of `side` (0 removed, 1 added). A
    /// tree that holds the moves holds each hunk moved into an existing commit.
    /// A line that stays in `@` is held where `taken` accepts a kept change.
    fn holds(&self, side: usize, line: usize, taken: &dyn Fn(&Goes<CommitId>) -> bool) -> bool {
        match &self.line_to {
            Some(sides) => match sides[side][line] {
                Some(commit) => taken(&Goes::New(commit)),
                None => taken(&Goes::Stays(Stay::Kept)),
            },
            None => destination(&self.goes).is_some() || taken(&self.goes),
        }
    }
}

/// What a planned change is, by the index of its path's entry.
#[derive(Clone)]
enum Part {
    /// A hunk of `files[file]`, by its byte ranges.
    Hunk { file: usize, left: Range<usize>, right: Range<usize> },
    /// The change of the executable bit of `files[file]`.
    Mode { file: usize },
    /// `wholes[whole]`.
    Whole { whole: usize },
}

impl Part {
    fn kind(&self, wholes: &[WholePath]) -> ChangeKind {
        match self {
            Self::Hunk { .. } => ChangeKind::Hunk,
            Self::Mode { .. } => ChangeKind::Mode,
            Self::Whole { whole } => wholes[*whole].kind,
        }
    }
}

/// One changed file: the parents' text and the working copy's.
struct ChangedFile {
    path: RepoPathBuf,
    left: Vec<u8>,
    right: Vec<u8>,
    deleted: bool,
    /// The executable bit in the parents and in `@`.
    executable: bool,
    right_executable: bool,
    copy_id: CopyId,
}

/// A path whose change has no hunks: added, or with no file on one side.
struct WholePath {
    path: RepoPathBuf,
    kind: ChangeKind,
    before: Option<TreeValue>,
    after: Option<TreeValue>,
}

/// A changed path, in the order of the diff: a file with hunks, or a whole path.
#[derive(Clone, Copy)]
enum PathEntry {
    File(usize),
    Whole(usize),
}

/// The changed paths: their files, their whole paths and their order.
struct Changed {
    files: Vec<ChangedFile>,
    wholes: Vec<WholePath>,
    order: Vec<PathEntry>,
}

/// The token of `--listed-at` in `request`, parsed.
fn listed_at<'a>(request: &AbsorbRequest<'a>) -> Result<Option<ListedAt<'a>>, VcsError> {
    request.listed_at.map(ListedAt::parse).transpose().map_err(backend("reading --listed-at"))
}

/// The token of the listing at `operation` whose digest is `digest`. Refused when `listed_at`
/// names another listing.
fn checked_listing(
    operation: &str,
    listed_at: Option<ListedAt<'_>>,
    digest: &str,
) -> Result<String, VcsError> {
    if let Some(listed_at) = listed_at {
        listed_at.agrees(digest).map_err(backend("checking the listing"))?;
    }
    Ok(listing::token(operation, digest))
}

/// The digest of a listing: the source, then each change in order, by its path and its
/// part of the path.
fn listing_digest(source: &Commit, changed: &Changed, planned: &[Planned]) -> String {
    let mut digest = Digest::default();
    digest.field(source.id().as_bytes());
    for change in planned {
        digest.field(change.path.as_internal_file_string().as_bytes());
        match &change.part {
            Part::Hunk { left, right, .. } => digest
                .field(ChangeKind::Hunk.name().as_bytes())
                .number(left.start)
                .number(left.end)
                .number(right.start)
                .number(right.end),
            Part::Mode { .. } => digest.field(ChangeKind::Mode.name().as_bytes()),
            Part::Whole { whole } => digest.field(changed.wholes[*whole].kind.name().as_bytes()),
        };
    }
    digest.hex()
}

/// Refuse a write with a new commit that takes no change, or in parallel with an `@` that
/// has children.
fn check_write(
    planned: &[Planned],
    request: &AbsorbRequest<'_>,
    has_children: bool,
    source_name: &str,
) -> Result<(), VcsError> {
    if let Some(empty) =
        (1..=request.commits.len()).find(|k| !planned.iter().any(|change| change.feeds(*k)))
    {
        return Err(backend("choosing the changes")(SplitError::EmptyCommit(empty)));
    }
    if request.placement == Placement::Parallel && has_children {
        return Err(backend("routing in parallel")(JjError::ParallelWithChildren(
            source_name.to_owned(),
        )));
    }
    Ok(())
}

impl JjRepository {
    /// Split the working-copy commit's changes to `request.paths`, all without any, into
    /// hunks against its parents, each with the commit it goes into: the one commit in
    /// `request.into`, default [`DEFAULT_INTO`], among the parents' ancestors that last
    /// changed every line the hunk replaces, or for an insertion the commit holding the lines
    /// on both sides. A path with no hunks, such as a new file, is one whole change that
    /// stays, with the destinations that take it. `request.choices` override. With `request.apply`, each commit takes its hunks,
    /// the descendants rebase, each `request.commits` entry becomes a new commit between `@`
    /// and its parents with the changes sent there, and the working copy keeps the rest, in
    /// one operation; else nothing is written. `request.listed_at` names the operation a
    /// listing read: the changes are read only when the repository is still at it after the
    /// snapshot.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] holding [`JjError::NoHunk`] for a choice of a change that does
    /// not exist, [`JjError::NotADestination`] for a move to a commit outside `into`,
    /// [`JjError::WholePathChanged`] for a move of a whole path into a commit with a later
    /// commit that changes the path, [`JjError::NoCommit`] or
    /// [`JjError::EmptyCommit`] for a new commit that a choice names wrongly or no change
    /// takes, [`JjError::UnknownOperation`] for a `listed_at` jj cannot resolve and
    /// [`JjError::RepositoryMoved`] when the repository has moved past it;
    /// [`VcsError::Immutable`]; and the errors of a write ([`JjRepository::write_conflict`]).
    pub fn absorb(&mut self, request: &AbsorbRequest<'_>) -> Result<Absorbed, VcsError> {
        Ok(self.route(request, Undoable::Absorb)?.absorbed)
    }

    /// The routing of [`JjRepository::absorb`], written as the operation of `kind`.
    pub(crate) fn route(
        &mut self,
        request: &AbsorbRequest<'_>,
        kind: Undoable,
    ) -> Result<Routed, VcsError> {
        let repo_paths = repo_paths(request.paths)?;
        let listed_at = listed_at(request)?;
        let into = request.into.unwrap_or(DEFAULT_INTO);
        let revsets = self.revsets()?;
        let (rewrite, listed) = self.rewrite_with(&revsets, !request.apply, |this, repo| {
            this.check_listed_operation(listed_at)?;
            let operation = this.repo.op_id().hex();
            let (source, is_working_copy, source_name) =
                this.source(repo, request.from, &revsets)?;
            let parents: Vec<String> = source.parent_ids().iter().map(CommitId::hex).collect();
            // A commit that no rewrite changes is no destination; the lines it wrote are
            // outside the domain, as a commit outside `--into` is.
            let expr = format!("({into}) & {} & ::({})", this.rewritable(), parents.join(" | "));
            let destinations = this.evaluate_named(repo, &expr, &revsets)?;
            let domain = this
                .resolve_expression(repo, &expr, &revsets, Some(this.prefixes()))?
                .into_inner()
                .0;
            let parent_tree = source
                .parent_tree(repo.index())
                .block_on()
                .map_err(backend("merging the parents"))?;
            let matcher = matcher(&repo_paths);
            let (changed, skipped) =
                this.changed_files(&parent_tree, &source.tree(), matcher.as_ref(), &source_name)?;
            let has_children = this.has_children(repo, &source)?;
            let mut planned =
                this.plan(repo, &source, &changed, (&domain, &destinations), request.start)?;
            let listing = checked_listing(
                &operation,
                listed_at,
                &listing_digest(&source, &changed, &planned),
            )?;
            for choice in request.choices {
                this.choose(repo, choice, &destinations, &revsets, &mut planned, request)?;
            }
            choose_lines(&changed, &mut planned, request)?;
            if request.apply {
                check_write(&planned, request, has_children, &source_name)?;
            }
            let targets: BTreeSet<&CommitId> =
                planned.iter().filter_map(|change| destination(&change.goes)).collect();
            let mut roots = vec![source.clone()];
            for id in targets {
                roots.push(repo.store().get_commit(id).map_err(backend("reading a commit"))?);
            }
            // A listing writes nothing to the store: the trees are built only to apply.
            let mut written = Vec::new();
            if request.apply {
                let moved = write_hunks(repo, &source, &parent_tree, &changed, &planned)?;
                written = Self::write_new_commits(
                    repo,
                    moved,
                    (&parent_tree, &changed, &planned),
                    (request.commits, request.placement),
                )?;
            }
            let hunks = this.describe(repo, &changed, &planned, &destinations, request.lines)?;
            let destinations = this.destinations(&destinations)?;
            let parents = this.change_infos(repo, source.parent_ids())?;
            let divergence = crate::native::divergence(repo, &source)?;
            let mutated = Mutated::new(source.clone(), None, roots, kind.description().to_owned());
            let source =
                Source { commit: source, working_copy: is_working_copy, divergence, parents };
            Ok((
                mutated,
                (operation, listing, source, hunks, destinations, skipped, written, has_children),
            ))
        })?;
        let (
            operation,
            listing,
            Source { commit: source, working_copy, divergence, parents },
            hunks,
            destinations,
            skipped,
            written,
            has_children,
        ) = listed;
        let (commits, messages) = self.new_commits(&written)?;
        let relist = crate::native::relist(&source, divergence.is_some(), &rewrite);
        let source_info = self.change_info(&source)?;
        let absorbed = Absorbed {
            operation,
            listing,
            at: crate::commit_id(source.id()),
            working_copy,
            divergence,
            parents,
            hunks,
            destinations,
            skipped,
            commits,
            messages,
            has_children,
            rewrite,
            relist,
        };
        Ok(Routed { absorbed, source: source_info })
    }

    /// The new commits `ids` as a report names them, and the full description of each.
    fn new_commits(&self, ids: &[CommitId]) -> Result<(Vec<ChangeInfo>, Vec<String>), VcsError> {
        ids.iter()
            .map(|id| {
                let commit =
                    self.repo.store().get_commit(id).map_err(backend("reading a commit"))?;
                Ok((self.change_info(&commit)?, commit.description().to_owned()))
            })
            .collect()
    }

    /// Whether `source` has children in `repo`.
    fn has_children(&self, repo: &MutableRepo, source: &Commit) -> Result<bool, VcsError> {
        let children = format!("children({})", source.id().hex());
        Ok(!self.evaluate(repo, &children, &Revsets::default())?.is_empty())
    }

    /// Refuse a repository that moved past the operation of `listed_at`.
    fn check_listed_operation(&self, listed_at: Option<ListedAt<'_>>) -> Result<(), VcsError> {
        listed_at.map_or(Ok(()), |listed_at| {
            self.check_at_operation(
                listed_at.operation,
                "checking the listing's operation",
                JjError::RepositoryMoved,
            )
        })
    }

    /// The source of an absorb: the one commit `from` names, or `@` without it. Whether it is
    /// `@`, and its name in a reason: `@` or its change ID.
    fn source(
        &self,
        repo: &MutableRepo,
        from: Option<&str>,
        revsets: &Revsets,
    ) -> Result<(Commit, bool, String), VcsError> {
        let working_copy = self.working_copy_in(repo)?;
        let Some(rev) = from else {
            return Ok((working_copy, true, WORKING_COPY_LABEL.to_owned()));
        };
        let source = self.one_source(repo, rev, revsets)?;
        if source.id() == working_copy.id() {
            return Ok((source, true, WORKING_COPY_LABEL.to_owned()));
        }
        let name = self.change_info(&source)?.id(IdKind::Change).to_owned();
        Ok((source, false, name))
    }

    /// The commits `ids` names, as a report names them.
    pub(crate) fn change_infos(
        &self,
        repo: &dyn Repo,
        ids: &[CommitId],
    ) -> Result<Vec<ChangeInfo>, VcsError> {
        ids.iter()
            .map(|id| {
                let commit = repo.store().get_commit(id).map_err(backend("reading a commit"))?;
                self.change_info(&commit)
            })
            .collect()
    }

    /// `commits` as destinations, with their full IDs.
    fn destinations(&self, commits: &[Commit]) -> Result<Vec<Destination>, VcsError> {
        commits
            .iter()
            .map(|commit| {
                Ok(Destination {
                    id: vcs::CommitId::new(commit.id().hex()),
                    change: self.change_info(commit)?,
                    divergence: crate::native::divergence(self.repo.as_ref(), commit)?,
                })
            })
            .collect()
    }

    /// `planned`'s changes of `changed` as a listing names them, numbered from 1.
    fn describe(
        &self,
        repo: &MutableRepo,
        changed: &Changed,
        planned: &[Planned],
        destinations: &[Commit],
        lines: &[LineTo],
    ) -> Result<Vec<AbsorbHunk>, VcsError> {
        planned
            .iter()
            .zip(hunk_lines(changed, planned))
            .enumerate()
            .map(|(index, (change, line_ranges))| {
                let goes = change.goes.clone().named(|id| {
                    let commit =
                        repo.store().get_commit(&id).map_err(backend("reading a commit"))?;
                    self.change_info(&commit)
                })?;
                let (before, after) = match &change.part {
                    Part::Hunk { file, left, right } => {
                        let text = &changed.files[*file];
                        (text.left[left.clone()].to_vec(), text.right[right.clone()].to_vec())
                    }
                    Part::Mode { .. } | Part::Whole { .. } => (Vec::new(), Vec::new()),
                };
                let (left, right) = line_ranges.map(|[left, right]| (left, right)).unzip();
                let fits = match change.part {
                    Part::Hunk { .. } => None,
                    Part::Mode { .. } | Part::Whole { .. } => Some(
                        destinations
                            .iter()
                            .filter(|commit| !change.blocked.contains_key(commit.id()))
                            .map(|commit| self.change_info(commit))
                            .collect::<Result<Vec<_>, _>>()?,
                    ),
                };
                Ok(AbsorbHunk {
                    number: index + 1,
                    path: Utf8PathBuf::from(change.path.as_internal_file_string()),
                    kind: change.part.kind(&changed.wholes),
                    left,
                    right,
                    goes,
                    before,
                    after,
                    lines: lines.iter().filter(|line| line.change == index + 1).cloned().collect(),
                    fits,
                })
            })
            .collect()
    }

    /// Apply `choice` to `planned`, refusing one that names nothing or that moves a whole
    /// path into a commit with a later commit that changes the path.
    fn choose(
        &self,
        repo: &MutableRepo,
        choice: &HunkChoice,
        destinations: &[Commit],
        revsets: &crate::Revsets,
        planned: &mut [Planned],
        request: &AbsorbRequest<'_>,
    ) -> Result<(), VcsError> {
        let refuse = |error| backend("choosing the changes")(error);
        let number = match choice {
            HunkChoice::Keep(hunk)
            | HunkChoice::New { hunk, .. }
            | HunkChoice::Move { hunk, .. } => *hunk,
        };
        let count = planned.len();
        let index = number
            .checked_sub(1)
            .filter(|index| *index < count)
            .ok_or_else(|| refuse(SplitError::NoChange { change: number, count }))?;
        let goes = match choice {
            HunkChoice::Keep(_) => Goes::Stays(Stay::Kept),
            HunkChoice::New { commit, .. } => {
                let count = request.commits.len();
                if !(1..=count).contains(commit) {
                    return Err(refuse(SplitError::NoCommit { commit: *commit, count }));
                }
                Goes::New(*commit)
            }
            HunkChoice::Move { rev, .. } => {
                let commit = self.one_commit(repo, rev, revsets)?;
                if !destinations.iter().any(|d| d.id() == commit.id()) {
                    return Err(backend("choosing the changes")(JjError::NotADestination(
                        rev.clone(),
                    )));
                }
                Goes::Into(commit.id().clone())
            }
        };
        let change = &mut planned[index];
        if let Some(blocker) = destination(&goes).and_then(|target| change.blocked.get(target)) {
            let blocker = repo.store().get_commit(blocker).map_err(backend("reading a commit"))?;
            let commit = self.change_info(&blocker)?.id(IdKind::Change).to_owned();
            return Err(backend("choosing the changes")(JjError::WholePathChanged {
                change: number,
                commit,
            }));
        }
        change.goes = goes;
        Ok(())
    }

    /// Each file's hunks, each with the commit its annotation over `domain` gives, kept
    /// only where jj's merge takes the hunk into that commit's file without a conflict;
    /// then a file's change of the executable bit; each whole path in its place, staying,
    /// with the `destinations` it does not fit. With [`Start::Source`], each hunk stays.
    fn plan(
        &self,
        repo: &MutableRepo,
        source: &Commit,
        changed: &Changed,
        (domain, destinations): (
            &std::sync::Arc<jj_lib::revset::ResolvedRevsetExpression>,
            &[Commit],
        ),
        start: Start,
    ) -> Result<Vec<Planned>, VcsError> {
        let mut planned = Vec::new();
        for entry in &changed.order {
            let index = match *entry {
                PathEntry::Whole(whole) => {
                    planned.push(Planned {
                        path: changed.wholes[whole].path.clone(),
                        part: Part::Whole { whole },
                        goes: Goes::Stays(Stay::WholePath),
                        line_to: None,
                        blocked: BTreeMap::new(),
                    });
                    continue;
                }
                PathEntry::File(index) => index,
            };
            let file = &changed.files[index];
            let ranges = match start {
                Start::Annotated => annotate(repo, source, file, domain)?,
                Start::Source => Vec::new(),
            };
            // Each target's text of the file, read once; none when it holds no plain file.
            let mut texts: BTreeMap<CommitId, Option<Vec<u8>>> = BTreeMap::new();
            // The hunks of the file each target takes so far, in line order: a hunk goes in
            // only when jj's merge takes it together with them.
            let mut taken: BTreeMap<CommitId, Vec<RangePair>> = BTreeMap::new();
            let diff = ContentDiff::by_line([&file.left, &file.right]);
            for hunk in diff.hunk_ranges().filter(|hunk| hunk.kind == DiffHunkKind::Different) {
                let (left, right) = (hunk.ranges[0].clone(), hunk.ranges[1].clone());
                let found = match start {
                    Start::Annotated => target(&ranges, &left),
                    Start::Source => None,
                };
                let goes = match found {
                    Some(commit) => {
                        let text = match texts.entry(commit.clone()) {
                            Entry::Occupied(found) => found.into_mut(),
                            Entry::Vacant(slot) => {
                                slot.insert(self.text_in(repo, &commit, &file.path)?)
                            }
                        };
                        match text.as_deref() {
                            Some(text) => {
                                let ranges = taken.entry(commit.clone()).or_default();
                                ranges.push((left.clone(), right.clone()));
                                if merges_cleanly(repo, text, file, ranges) {
                                    Goes::Into(commit)
                                } else {
                                    ranges.pop();
                                    Goes::Stays(Stay::WouldConflict(commit))
                                }
                            }
                            None => Goes::Stays(Stay::NoCommit),
                        }
                    }
                    None if start == Start::Source => Goes::Stays(Stay::Kept),
                    None => Goes::Stays(Stay::NoCommit),
                };
                let part = Part::Hunk { file: index, left, right };
                planned.push(Planned {
                    path: file.path.clone(),
                    part,
                    goes,
                    line_to: None,
                    blocked: BTreeMap::new(),
                });
            }
            if !file.deleted && file.executable != file.right_executable {
                planned.push(Planned {
                    path: file.path.clone(),
                    part: Part::Mode { file: index },
                    goes: Goes::Stays(Stay::WholePath),
                    line_to: None,
                    blocked: BTreeMap::new(),
                });
            }
        }
        let parents: Vec<String> = source.parent_ids().iter().map(CommitId::hex).collect();
        self.block_wholes(repo, destinations, &parents, &mut planned)?;
        Ok(planned)
    }

    /// Fill in `blocked` for each whole change of `planned`: a destination is blocked when a
    /// commit after it, up to `parents`, changes the path (for a change of the executable
    /// bit: the bit, or whether a file is there). jj's merge of the change into a blocked
    /// destination, or the rebase of that later commit, would conflict.
    fn block_wholes(
        &self,
        repo: &MutableRepo,
        destinations: &[Commit],
        parents: &[String],
        planned: &mut [Planned],
    ) -> Result<(), VcsError> {
        let wholes: Vec<usize> = (0..planned.len())
            .filter(|index| !matches!(planned[*index].part, Part::Hunk { .. }))
            .collect();
        if wholes.is_empty() {
            return Ok(());
        }
        let heads = parents.join(" | ");
        // Whether a commit changes the path of a whole change, by the change's index.
        let mut known_changes: BTreeMap<(CommitId, usize), bool> = BTreeMap::new();
        for target in destinations {
            let later = self.evaluate(
                repo,
                &format!("{}..({heads})", target.id().hex()),
                &Revsets::default(),
            )?;
            for &index in &wholes {
                let change = &planned[index];
                let bit_only = matches!(change.part, Part::Mode { .. });
                // `later` comes children first: the last commit found is nearest to `target`.
                let mut nearest = None;
                for commit in &later {
                    let key = (commit.id().clone(), index);
                    let touches = if let Some(known) = known_changes.get(&key) {
                        *known
                    } else {
                        let found = changes_path(repo, commit, &change.path, bit_only)?;
                        known_changes.insert(key, found);
                        found
                    };
                    if touches {
                        nearest = Some(commit.id().clone());
                    }
                }
                if let Some(nearest) = nearest {
                    planned[index].blocked.insert(target.id().clone(), nearest);
                }
            }
        }
        Ok(())
    }

    /// The file at `path` in commit `id`; none when the commit holds no plain file there.
    fn text_in(
        &self,
        repo: &MutableRepo,
        id: &CommitId,
        path: &RepoPathBuf,
    ) -> Result<Option<Vec<u8>>, VcsError> {
        let commit = repo.store().get_commit(id).map_err(backend("reading a commit"))?;
        let value = commit
            .tree()
            .path_value(path)
            .block_on()
            .map_err(backend("finding a path in a tree"))?;
        match value.as_resolved() {
            Some(Some(TreeValue::File { id, .. })) => self.read_file(path, id).map(Some),
            _ => Ok(None),
        }
    }

    /// The working-copy commit in `repo`.
    fn working_copy_in(&self, repo: &MutableRepo) -> Result<Commit, VcsError> {
        let id = repo
            .view()
            .get_wc_commit_id(&self.workspace)
            .ok_or_else(|| VcsError::NoWorkingCopy(self.root.clone()))?;
        repo.store().get_commit(id).map_err(backend("reading @"))
    }

    /// The paths `matcher` takes that changed from `parent` to `source`: the files on both
    /// sides, or deleted, which split into hunks; the paths with no file on one side or
    /// added, each one whole change; and the paths skipped, with the reason.
    /// A path with a file that does not hold text on either side is skipped: it has no lines
    /// to absorb. `source_name` names the source in the reason of a conflicted path.
    fn changed_files(
        &self,
        parent: &jj_lib::merged_tree::MergedTree,
        source: &jj_lib::merged_tree::MergedTree,
        matcher: &dyn Matcher,
        source_name: &str,
    ) -> Result<(Changed, Skipped), VcsError> {
        let mut changed = Changed { files: Vec::new(), wholes: Vec::new(), order: Vec::new() };
        let mut skipped = Vec::new();
        let mut stream = parent.diff(source, matcher);
        while let Some(entry) = stream.next().block_on() {
            let values = entry.values.map_err(backend("comparing the trees"))?;
            let shown = || Utf8PathBuf::from(entry.path.as_internal_file_string());
            let (Some(before), Some(after)) =
                (values.before.as_resolved(), values.after.as_resolved())
            else {
                let side =
                    if values.before.as_resolved().is_none() { "the parents" } else { source_name };
                skipped.push((shown(), format!("conflicted in {side}")));
                continue;
            };
            let file = match (before, after) {
                (None, None) => continue,
                (Some(TreeValue::File { id, executable, copy_id }), None) => {
                    Some((id, *executable, copy_id, None))
                }
                (
                    Some(TreeValue::File { id, executable, copy_id }),
                    Some(TreeValue::File { id: right_id, executable: right_executable, .. }),
                ) => Some((id, *executable, copy_id, Some((right_id, *right_executable)))),
                _ => None,
            };
            let Some((left_id, executable, copy_id, right)) = file else {
                let binary = |value: Option<&TreeValue>| match value {
                    Some(TreeValue::File { id, .. }) => {
                        Ok(vcs::split::is_binary(&self.read_file(&entry.path, id)?))
                    }
                    _ => Ok::<_, VcsError>(false),
                };
                if binary(before.as_ref())? || binary(after.as_ref())? {
                    skipped.push((shown(), vcs::split::BINARY_REASON.to_owned()));
                    continue;
                }
                let kind = match (before, after) {
                    (None, _) => ChangeKind::Added,
                    (_, None) => ChangeKind::Deleted,
                    _ => ChangeKind::Other,
                };
                changed.order.push(PathEntry::Whole(changed.wholes.len()));
                changed.wholes.push(WholePath {
                    path: entry.path,
                    kind,
                    before: before.clone(),
                    after: after.clone(),
                });
                continue;
            };
            let (right, deleted, right_executable) = match right {
                Some((id, right_executable)) => {
                    (self.read_file(&entry.path, id)?, false, right_executable)
                }
                None => (Vec::new(), true, executable),
            };
            let left = self.read_file(&entry.path, left_id)?;
            if vcs::split::is_binary(&left) || vcs::split::is_binary(&right) {
                skipped.push((shown(), vcs::split::BINARY_REASON.to_owned()));
                continue;
            }
            if [&left, &right]
                .iter()
                .any(|text| vcs::split::has_too_many_lines(text, self.access.limit))
            {
                skipped.push((shown(), vcs::split::TOO_MANY_LINES_REASON.to_owned()));
                continue;
            }
            // An empty file has no lines: its deletion is one whole change.
            if deleted && left.is_empty() {
                changed.order.push(PathEntry::Whole(changed.wholes.len()));
                changed.wholes.push(WholePath {
                    path: entry.path,
                    kind: ChangeKind::Deleted,
                    before: before.clone(),
                    after: None,
                });
                continue;
            }
            changed.order.push(PathEntry::File(changed.files.len()));
            changed.files.push(ChangedFile {
                path: entry.path,
                left,
                right,
                deleted,
                executable,
                right_executable,
                copy_id: copy_id.clone(),
            });
        }
        Ok((changed, skipped))
    }

    /// Write each of `commits` as a new commit, after the moves into existing commits, placed
    /// as `placement` says. `moved` is the source after the moves: the source rebased onto
    /// the rewritten commits, with the same tree. Under the source, commit K takes the changes
    /// sent to commits 1 to K and the commits form a chain between the source and its
    /// parents, with the source on the last. In parallel, commit K takes only its own changes
    /// and stands on the parents of the source, and the source keeps the changes that stay. A
    /// new commit's tree is jj's merge of the rebased parents with the change from `parent`
    /// and the moved hunks to `parent` with its changes too. The new commits' IDs, commit 1
    /// first.
    fn write_new_commits(
        repo: &mut MutableRepo,
        moved: Option<Commit>,
        (parent, changed, planned): (&MergedTree, &Changed, &[Planned]),
        (commits, placement): (&[String], Placement),
    ) -> Result<Vec<CommitId>, VcsError> {
        // A source that a new commit takes changes from is not empty, so the moves keep it.
        let Some(at) = moved.filter(|_| !commits.is_empty()) else {
            return Ok(Vec::new());
        };
        let rebased =
            at.parent_tree(repo.index()).block_on().map_err(backend("merging the parents"))?;
        let paths: BTreeSet<&RepoPathBuf> =
            planned.iter().filter(|change| change.feeds_new()).map(|change| &change.path).collect();
        let with = |taken: &dyn Fn(&Goes<CommitId>) -> bool| -> Result<MergedTree, VcsError> {
            let values = paths
                .iter()
                .map(|path| Ok((*path, path_value(repo, changed, planned, path, taken)?)))
                .collect::<Result<BTreeMap<_, _>, VcsError>>()?;
            let mut builder = MergedTreeBuilder::new(parent.clone());
            for (path, value) in &values {
                // A path with no file stays as the parents hold it: a removal would also
                // remove a directory there, which a later check could then not see.
                let base = parent.path_value(path).block_on().map_err(backend("reading a tree"))?;
                let directory = matches!(base.as_resolved(), Some(Some(TreeValue::Tree(_))));
                if value.is_some() || !directory {
                    builder.set_or_remove((*path).clone(), value.clone());
                }
            }
            let tree = builder.write_tree().block_on().map_err(backend("writing a tree"))?;
            check_written(&tree, &values)?;
            Ok(tree)
        };
        // Whether new commit `commit` holds a change that goes into new commit `to`.
        let receives = |commit: usize, to: usize| match placement {
            Placement::UnderWorkingCopy => to <= commit,
            Placement::Parallel => to == commit,
        };
        let moved = with(&|_| false)?;
        let taken = (1..=commits.len())
            .map(|commit| with(&|goes| matches!(goes, Goes::New(k) if receives(commit, *k))))
            .collect::<Result<Vec<_>, _>>()?;
        // Every tree is checked before the first commit, so a refusal writes no commit.
        for (index, tree) in taken.iter().enumerate() {
            let chosen = planned
                .iter()
                .filter(|change| {
                    (1..=commits.len()).any(|k| receives(index + 1, k) && change.feeds(k))
                })
                .map(|change| change.path.as_ref())
                .collect();
            crate::split::confined(&moved, tree, &chosen)?;
        }
        // In parallel, `@` drops what the new commits take: its tree, less every change, plus
        // the changes that stay and the moved hunks.
        let staying = match placement {
            Placement::UnderWorkingCopy => None,
            Placement::Parallel => {
                let all = with(&|_| true)?;
                let kept = with(&|goes| !matches!(goes, Goes::New(_)))?;
                let tree = MergedTree::merge(Merge::from_vec(vec![
                    (at.tree(), WORKING_COPY_LABEL.to_owned()),
                    (all, ALL_CHANGES_LABEL.to_owned()),
                    (kept, KEPT_LABEL.to_owned()),
                ]))
                .block_on()
                .map_err(backend("merging the tree of @"))?;
                let moved: HashSet<&RepoPath> = paths.iter().map(AsRef::as_ref).collect();
                crate::split::confined(&at.tree(), &tree, &moved)?;
                Some(tree)
            }
        };
        let mut written: Vec<CommitId> = Vec::with_capacity(commits.len());
        for ((index, description), taken) in commits.iter().enumerate().zip(taken) {
            let commit = index + 1;
            let tree = MergedTree::merge(Merge::from_vec(vec![
                (rebased.clone(), PARENTS_LABEL.to_owned()),
                (moved.clone(), MOVED_LABEL.to_owned()),
                (taken, format!("{NEW_COMMIT_LABEL} {commit}")),
            ]))
            .block_on()
            .map_err(backend("merging a new commit's tree"))?;
            let parents = match (placement, written.last()) {
                (Placement::UnderWorkingCopy, Some(last)) => vec![last.clone()],
                _ => at.parent_ids().to_vec(),
            };
            let new = repo
                .new_commit(parents, tree)
                .set_description(description.as_str())
                .write()
                .block_on()
                .map_err(backend("writing a new commit"))?;
            written.push(new.id().clone());
        }
        let rewritten = repo.rewrite_commit(&at).block_on();
        let rewritten = match (staying, written.last()) {
            (Some(tree), _) => rewritten.set_tree(tree),
            (None, Some(last)) => rewritten.set_parents(vec![last.clone()]),
            (None, None) => rewritten,
        };
        rewritten.write().block_on().map_err(backend("rewriting @"))?;
        Ok(written)
    }
}

/// Refuse a `tree` that lost one of the `values` written into it. A tree holds a file or a
/// directory at one path, so a file that keeps lines and the directory that replaces it
/// cannot both go into a commit. The refusal names the file.
pub(crate) fn check_written(
    tree: &MergedTree,
    values: &BTreeMap<&RepoPathBuf, Option<TreeValue>>,
) -> Result<(), VcsError> {
    for (path, value) in values {
        let held = tree.path_value(path).block_on().map_err(backend("reading a tree"))?;
        // A removed file can give its path to a directory.
        let kept = match (held.as_resolved(), value) {
            (Some(Some(TreeValue::Tree(_))), None) => true,
            (held, value) => held == Some(value),
        };
        if !kept {
            // A lost entry under a file that keeps lines names that file.
            let file = path
                .ancestors()
                .skip(1)
                .find(|at| values.iter().any(|(set, value)| set.as_ref() == *at && value.is_some()))
                .unwrap_or(path.as_ref());
            let file = Utf8PathBuf::from(file.as_internal_file_string());
            return Err(backend("choosing the changes")(SplitError::DraggedPath(file)));
        }
    }
    Ok(())
}

/// The conflict labels of a new commit's tree merge: the parents of `@` after the moves, the
/// parents with the moved hunks, and the parents with the new commit's changes too.
const PARENTS_LABEL: &str = "parents of @";
const MOVED_LABEL: &str = "parents with the absorbed hunks";
const NEW_COMMIT_LABEL: &str = "new commit";

/// The conflict labels of `@`'s tree merge in parallel: `@`, the parents with every change
/// of the paths that feed a new commit, and the parents with the changes that stay.
const WORKING_COPY_LABEL: &str = "@";
const ALL_CHANGES_LABEL: &str = "parents with every change";
const KEPT_LABEL: &str = "parents with the changes that stay";

/// The value of `path` with the hunks moved into existing commits and the parts of changes
/// that `taken` accepts: the value in `@` when that is every change of the path.
fn path_value(
    repo: &MutableRepo,
    changed: &Changed,
    planned: &[Planned],
    path: &RepoPathBuf,
    taken: &dyn Fn(&Goes<CommitId>) -> bool,
) -> Result<Option<TreeValue>, VcsError> {
    let mine: Vec<&Planned> = planned.iter().filter(|change| &change.path == path).collect();
    // A change without line choices is held whole or not at all, by any of its lines.
    let held = |change: &Planned| change.holds(0, 0, taken);
    let file = mine.iter().find_map(|change| match change.part {
        Part::Hunk { file, .. } | Part::Mode { file } => Some(&changed.files[file]),
        Part::Whole { .. } => None,
    });
    let Some(file) = file else {
        // A whole path is one change.
        let whole = mine.iter().find_map(|change| match change.part {
            Part::Whole { whole } => Some((&changed.wholes[whole], held(change))),
            Part::Hunk { .. } | Part::Mode { .. } => None,
        });
        return Ok(whole.and_then(
            |(whole, held)| {
                if held { whole.after.clone() } else { whole.before.clone() }
            },
        ));
    };
    let whole = |change: &Planned| match &change.line_to {
        Some(sides) => sides
            .iter()
            .enumerate()
            .all(|(side, lines)| (0..lines.len()).all(|line| change.holds(side, line, taken))),
        None => held(change),
    };
    if file.deleted && mine.iter().all(|change| whole(change)) {
        return Ok(None);
    }
    let executable =
        if mine.iter().any(|change| matches!(change.part, Part::Mode { .. }) && held(change)) {
            file.right_executable
        } else {
            file.executable
        };
    let mut bytes = Vec::with_capacity(file.right.len());
    let mut at = 0;
    for change in &mine {
        if let Part::Hunk { left, right, .. } = &change.part {
            bytes.extend_from_slice(&file.left[at..left.start]);
            at = left.end;
            push_hunk(
                &mut bytes,
                [&file.left[left.clone()], &file.right[right.clone()]],
                &|side, line| change.holds(side, line, taken),
            );
        }
    }
    bytes.extend_from_slice(&file.left[at..]);
    let id = repo
        .store()
        .write_file(&file.path, &mut bytes.as_slice())
        .block_on()
        .map_err(backend("writing a file of a new commit"))?;
    Ok(Some(TreeValue::File { id, executable, copy_id: file.copy_id.clone() }))
}

/// The line ranges of each change of `planned` that is a hunk, from 0: in the parents' file,
/// then in the working copy's file.
fn hunk_lines(changed: &Changed, planned: &[Planned]) -> Vec<Option<[Range<usize>; 2]>> {
    // The hunks of a file are in text order.
    let mut counters: Vec<[LineCounter<'_>; 2]> = changed
        .files
        .iter()
        .map(|file| [LineCounter::new(&file.left), LineCounter::new(&file.right)])
        .collect();
    planned
        .iter()
        .map(|change| match &change.part {
            Part::Hunk { file, left, right } => {
                let [left_lines, right_lines] = &mut counters[*file];
                Some([left_lines.lines(left), right_lines.lines(right)])
            }
            Part::Mode { .. } | Part::Whole { .. } => None,
        })
        .collect()
}

/// Apply the line choices of `request` to `planned`, refusing one that names nothing, or
/// that divides a hunk that goes into an existing commit.
fn choose_lines(
    changed: &Changed,
    planned: &mut [Planned],
    request: &AbsorbRequest<'_>,
) -> Result<(), VcsError> {
    if request.lines.is_empty() {
        return Ok(());
    }
    let ranges = hunk_lines(changed, planned);
    let count = planned.len();
    for choice in request.lines {
        let hunk = choice.change;
        let index = hunk.checked_sub(1).filter(|index| *index < count).ok_or_else(|| {
            backend("choosing the changes")(SplitError::NoChange { change: hunk, count })
        })?;
        let change = &mut planned[index];
        let to = match change.goes {
            Goes::New(commit) => Some(commit),
            Goes::Stays(_) => None,
            Goes::Into(_) => {
                return Err(backend("choosing the changes")(JjError::LinesIntoExisting(hunk)));
            }
        };
        assign_lines(
            choice,
            ranges[index].as_ref(),
            to,
            &mut change.line_to,
            request.commits.len(),
        )
        .map_err(backend("choosing the changes"))?;
    }
    Ok(())
}

/// jj's merge takes the hunks `ranges`, each replacing its left range of `file`'s parents'
/// text with its right range of the working-copy text, into `target`, the file in the
/// hunks' commit, without a conflict, as `absorb_hunks` merges them: the commit's text, less
/// the parents', plus the hunks.
fn merges_cleanly(
    repo: &MutableRepo,
    target: &[u8],
    file: &ChangedFile,
    ranges: &[RangePair],
) -> bool {
    let applied = combine(&file.left, &file.right, ranges);
    let inputs = Merge::from_vec(vec![target, file.left.as_slice(), applied.as_slice()]);
    try_merge(&inputs, repo.store().merge_options()).is_some()
}

/// The commit `goes` sends a hunk into; none when it stays.
fn destination(goes: &Goes<CommitId>) -> Option<&CommitId> {
    match goes {
        Goes::Into(commit) => Some(commit),
        Goes::Stays(_) | Goes::New(_) => None,
    }
}

/// Move each planned hunk into its target, rebase the descendants, and leave the rest in
/// `source`, as jj's `absorb` writes. The source after the moves; none when jj abandons it,
/// left empty without a description.
fn write_hunks(
    repo: &mut MutableRepo,
    source: &Commit,
    parent_tree: &jj_lib::merged_tree::MergedTree,
    changed: &Changed,
    planned: &[Planned],
) -> Result<Option<Commit>, VcsError> {
    let trees = target_trees(repo, changed, planned, parent_tree)?;
    if trees.is_empty() {
        return Ok(Some(source.clone()));
    }
    // Every tree is checked before the first rewrite, so a refusal writes nothing.
    let mut selected = HashMap::with_capacity(trees.len());
    for (commit, builder) in trees {
        let tree = builder.write_tree().block_on().map_err(backend("writing a tree"))?;
        let chosen: HashSet<&RepoPath> = planned
            .iter()
            .filter(|change| destination(&change.goes) == Some(&commit))
            .map(|change| change.path.as_ref())
            .collect();
        crate::split::confined(parent_tree, &tree, &chosen)?;
        selected.insert(commit, MergedTreeBuilder::new(tree));
    }
    let absorb_source = AbsorbSource::from_tree(source.clone(), source.tree(), parent_tree.clone())
        .block_on()
        .map_err(backend("reading the source's parents"))?;
    let stats = absorb_hunks(repo, &absorb_source, selected)
        .block_on()
        .map_err(backend("absorbing the hunks"))?;
    Ok(stats.rewritten_source)
}

/// Whether `commit` changes `path` against its parents. With `bit_only`, only the executable
/// bit counts, and a path that holds no file in `commit`. A change of an entry that is not a
/// directory at a parent path of `path` also counts: a tree cannot hold that entry and a
/// directory with `path` in it.
fn changes_path(
    repo: &MutableRepo,
    commit: &Commit,
    path: &RepoPathBuf,
    bit_only: bool,
) -> Result<bool, VcsError> {
    let after_tree = commit.tree();
    let before_tree =
        commit.parent_tree(repo.index()).block_on().map_err(backend("merging the parents"))?;
    let values = |at: &RepoPath| -> Result<[MergedTreeValue; 2], VcsError> {
        let value = |tree: &MergedTree| {
            tree.path_value(at).block_on().map_err(backend("finding a path in a tree"))
        };
        Ok([value(&before_tree)?, value(&after_tree)?])
    };
    let [before, after] = values(path)?;
    let executable = |value: &MergedTreeValue| match value.as_resolved() {
        Some(Some(TreeValue::File { executable, .. })) => Some(*executable),
        _ => None,
    };
    let changed = if bit_only {
        executable(&after).is_none() || executable(&before) != executable(&after)
    } else {
        before != after
    };
    if changed {
        return Ok(true);
    }
    let directory = |value: &MergedTreeValue| {
        matches!(value.as_resolved(), Some(None | Some(TreeValue::Tree(_))))
    };
    for parent in path.ancestors().skip(1).filter(|at| !at.is_root()) {
        let [before, after] = values(parent)?;
        if before != after && !(directory(&before) && directory(&after)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// For each commit a change goes into, the parents' tree with that commit's changes applied:
/// its hunks, its changes of the executable bit and its whole paths.
fn target_trees(
    repo: &MutableRepo,
    changed: &Changed,
    planned: &[Planned],
    parent_tree: &jj_lib::merged_tree::MergedTree,
) -> Result<BTreeMap<CommitId, MergedTreeBuilder>, VcsError> {
    // Each file of each commit: its hunks, and whether its bit goes there.
    let mut selected: BTreeMap<(CommitId, usize), (Vec<RangePair>, bool)> = BTreeMap::new();
    let mut wholes: Vec<(CommitId, &WholePath)> = Vec::new();
    for change in planned {
        let Some(target) = destination(&change.goes) else {
            continue;
        };
        match &change.part {
            Part::Hunk { file, left, right } => selected
                .entry((target.clone(), *file))
                .or_default()
                .0
                .push((left.clone(), right.clone())),
            Part::Mode { file } => selected.entry((target.clone(), *file)).or_default().1 = true,
            Part::Whole { whole } => wholes.push((target.clone(), &changed.wholes[*whole])),
        }
    }
    let mut trees: BTreeMap<CommitId, MergedTreeBuilder> = BTreeMap::new();
    for ((commit, index), (ranges, mode)) in selected {
        let file = &changed.files[index];
        let text = combine(&file.left, &file.right, &ranges);
        let value = if text.is_empty() && file.deleted {
            None
        } else {
            let id = repo
                .store()
                .write_file(&file.path, &mut text.as_slice())
                .block_on()
                .map_err(backend("writing a hunk's file"))?;
            let executable = if mode { file.right_executable } else { file.executable };
            Some(TreeValue::File { id, executable, copy_id: file.copy_id.clone() })
        };
        trees
            .entry(commit)
            .or_insert_with(|| MergedTreeBuilder::new(parent_tree.clone()))
            .set_or_remove(file.path.clone(), value);
    }
    for (commit, whole) in wholes {
        trees
            .entry(commit)
            .or_insert_with(|| MergedTreeBuilder::new(parent_tree.clone()))
            .set_or_remove(whole.path.clone(), whole.after.clone());
    }
    Ok(trees)
}

/// The commit a hunk replacing `left` goes into, from the parents' file's annotation
/// `ranges`, compacted: the one range that holds `left`; for an insertion, the range it
/// sits in or ends, unless another range starts where it sits.
fn target(ranges: &[(CommitId, Range<usize>)], left: &Range<usize>) -> Option<CommitId> {
    let at = ranges.iter().position(|(_, range)| range.end >= left.end)?;
    let (commit, range) = &ranges[at];
    let between = left.is_empty()
        && range.end == left.start
        && ranges.get(at + 1).is_some_and(|(_, next)| next.start == left.start);
    (range.start <= left.start && !between).then(|| commit.clone())
}

/// `left` with each `(left, right)` byte range pair replaced by `right`'s bytes.
pub(crate) fn combine(left: &[u8], right: &[u8], ranges: &[RangePair]) -> Vec<u8> {
    let mut text = Vec::with_capacity(right.len());
    let mut at = 0;
    for (from, to) in ranges {
        text.extend_from_slice(&left[at..from.start]);
        text.extend_from_slice(&right[to.clone()]);
        at = from.end;
    }
    text.extend_from_slice(&left[at..]);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(byte: u8) -> CommitId {
        CommitId::new(vec![byte])
    }

    #[test]
    fn a_hunk_inside_one_range_goes_to_its_commit_and_one_across_two_stays() {
        let ranges = [(id(1), 0..10), (id(2), 10..20)];
        assert_eq!(target(&ranges, &(2..4)), Some(id(1)));
        assert_eq!(target(&ranges, &(12..20)), Some(id(2)));
        assert_eq!(target(&ranges, &(8..12)), None);
    }

    #[test]
    fn an_insertion_goes_to_the_range_around_it_and_between_two_stays() {
        let ranges = [(id(1), 0..10), (id(2), 10..20)];
        assert_eq!(target(&ranges, &(4..4)), Some(id(1)));
        assert_eq!(target(&ranges, &(10..10)), None);
        assert_eq!(target(&ranges, &(20..20)), Some(id(2)));
        assert_eq!(target(&ranges, &(0..0)), Some(id(1)));
    }

    #[test]
    fn combine_replaces_each_selected_range() {
        assert_eq!(combine(b"abcdef", b"aXcdYf", &[(1..2, 1..2), (4..5, 4..5)]), b"aXcdYf");
        assert_eq!(combine(b"abcdef", b"aXcdYf", &[(4..5, 4..5)]), b"abcdYf");
        assert_eq!(combine(b"ab", b"aZZb", &[(1..1, 1..3)]), b"aZZb");
    }
}
