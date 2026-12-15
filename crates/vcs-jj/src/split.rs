//! `split`: the changes of a mutable commit, `@` by default, divided between new commits
//! under it or beside it (spec §7.5.6, `DESIGN.md` §I8).

use std::collections::HashSet;
use std::ops::Range;

use camino::Utf8PathBuf;
use futures::StreamExt as _;
use jj_lib::backend::{CommitId, CopyId, TreeValue};
use jj_lib::commit::Commit;
use jj_lib::diff::{ContentDiff, DiffHunkKind};
use jj_lib::matchers::{EverythingMatcher, Matcher, PrefixMatcher};
use jj_lib::merged_tree::MergedTree;
use jj_lib::merged_tree_builder::MergedTreeBuilder;
use jj_lib::object_id::ObjectId as _;
use jj_lib::repo::{MutableRepo, Repo};
use jj_lib::repo_path::{RepoPath, RepoPathBuf};
use pollster::FutureExt as _;
use vcs::{ChangeInfo, VcsError};

use crate::absorb::{LineCounter, RangePair};
use crate::native::{Mutated, Rewrite};
use crate::{JjError, JjRepository, Revsets, backend};

/// The operation a write records.
pub(crate) const DESCRIPTION: &str = "split in triad";

/// How a refusal names the working-copy commit, as jj does.
const WORKING_COPY: &str = "@";

/// git's binary rule: a NUL byte within this many leading bytes makes a file binary.
const BINARY_SNIFF_BYTES: usize = 8000;

/// What one change of the working copy is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    /// A hunk of a file that holds text on both sides.
    Hunk,
    Added,
    Deleted,
    /// A file that holds a NUL byte in its first bytes on one side.
    Binary,
    /// A change of the executable bit.
    Mode,
    /// A change with a symbolic link or a submodule on one side.
    Other,
}

impl ChangeKind {
    /// The name the listing and `--json` give.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Hunk => "hunk",
            Self::Added => "added",
            Self::Deleted => "deleted",
            Self::Binary => "binary",
            Self::Mode => "mode",
            Self::Other => "other",
        }
    }
}

/// The side of a hunk a line is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineSide {
    /// A line of the parents' file that the hunk removes.
    Removed,
    /// A line of the source's file that the hunk adds.
    Added,
}

impl LineSide {
    /// The name the listing, `--json` and the errors give.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Removed => "removed",
            Self::Added => "added",
        }
    }
}

/// Lines of one hunk that go into a commit, in place of the hunk's own choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineTo {
    /// The hunk, from 1.
    pub change: usize,
    pub side: LineSide,
    /// The lines, from 0, end excluded: in the parents' file for [`LineSide::Removed`], in the
    /// source's file for [`LineSide::Added`].
    pub lines: Range<usize>,
    /// The commit, from 1.
    pub commit: usize,
}

/// Where the new commits go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Placement {
    /// A chain on the parents of the source, with the source on the last commit.
    #[default]
    UnderWorkingCopy,
    /// Each commit on the parents of the source, beside it.
    Parallel,
}

/// What a `split` call lists and writes.
#[derive(Debug, Clone, Copy)]
pub struct SplitRequest<'a> {
    /// The revset of the one commit to split; `@` without one.
    pub rev: Option<&'a str>,
    /// The paths to list; all without any.
    pub paths: &'a [Utf8PathBuf],
    /// The description of each new commit, commit 1 first.
    pub commits: &'a [String],
    /// Each `(change, commit)`: change N goes into commit K, both from 1.
    pub to: &'a [(usize, usize)],
    /// Lines of hunks that go into a commit other than their hunk's. A later choice of a line
    /// replaces an earlier one.
    pub lines: &'a [LineTo],
    pub placement: Placement,
    pub apply: bool,
    /// The operation a listing read; the write refuses when the repository moved past it.
    pub listed_at: Option<&'a str>,
}

/// One change of the source commit against its parents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitChange {
    /// From 1, in path order then line order.
    pub number: usize,
    pub path: Utf8PathBuf,
    pub kind: ChangeKind,
    /// For a hunk: the lines it replaces in the parents' file, from 0, end excluded.
    pub left: Option<Range<usize>>,
    /// For a hunk: the lines it holds in the source's file.
    pub right: Option<Range<usize>>,
    /// For a hunk: its lines as the parents' file holds them. Empty for a whole path.
    pub before: Vec<u8>,
    /// For a hunk: its lines as the source's file holds them.
    pub after: Vec<u8>,
    /// The commit it goes into, from 1; none when it stays in the source.
    pub to: Option<usize>,
    /// For a hunk: the line choices of the request that name it, in request order.
    pub lines: Vec<LineTo>,
}

/// What `split` found, and on `--apply` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Split {
    /// The full ID of the operation the changes were read at, after the snapshot.
    pub operation: String,
    /// The commit split, as the listing read it.
    pub source: ChangeInfo,
    pub source_id: vcs::CommitId,
    /// The source is the working-copy commit.
    pub working_copy: bool,
    /// The parents of the source, first parent first.
    pub parents: Vec<ChangeInfo>,
    /// The source has children, so `--parallel` refuses.
    pub has_children: bool,
    pub changes: Vec<SplitChange>,
    /// Paths it cannot divide, with the reason.
    pub skipped: Vec<(Utf8PathBuf, String)>,
    /// The new commits, commit 1 first; empty before a write.
    pub commits: Vec<ChangeInfo>,
    /// The source after a write; none before it.
    pub written_source: Option<ChangeInfo>,
    pub rewrite: Rewrite,
}

/// One changed path and what it takes to write any subset of its changes.
struct PathChange {
    path: RepoPathBuf,
    /// The value in the parents' tree; none for an addition.
    before: Option<TreeValue>,
    /// The value in the source; none for a deletion.
    after: Option<TreeValue>,
    text: Option<TextFile>,
}

/// A file that holds text on both sides.
struct TextFile {
    left: Vec<u8>,
    right: Vec<u8>,
    executable: [bool; 2],
    copy_id: CopyId,
}

/// One change, by the index of its path.
struct Item {
    path: usize,
    kind: ChangeKind,
    /// For a hunk: its byte ranges in the parents' file and the source's.
    ranges: Option<RangePair>,
    /// For a hunk: its line ranges, from 0, in the same files.
    lines: Option<[Range<usize>; 2]>,
    to: Option<usize>,
    /// For a hunk with line choices: the commit of each line, removed lines then added lines.
    line_to: Option<LineTargets>,
}

impl Item {
    /// Each commit a part of the change goes into, none for a part that stays.
    fn targets(&self) -> impl Iterator<Item = Option<usize>> + '_ {
        let lines = self.line_to.iter().flatten().flatten().copied();
        std::iter::once(self.to).filter(|_| self.line_to.is_none()).chain(lines)
    }

    /// Whether `holds` takes every part of the change, none, or some.
    fn held(&self, holds: &dyn Fn(Option<usize>) -> bool) -> Held {
        let (mut any, mut all) = (false, true);
        for target in self.targets() {
            let taken = holds(target);
            any |= taken;
            all &= taken;
        }
        match (any, all) {
            (_, true) => Held::All,
            (false, _) => Held::None,
            _ => Held::Some,
        }
    }
}

/// How much of a change a tree holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    None,
    Some,
    All,
}

/// The changed paths and their changes, with the paths skipped.
type Listing = (Vec<PathChange>, Vec<Item>, Vec<(Utf8PathBuf, String)>);

impl JjRepository {
    /// List the changes of the commit `request.rev` names, `@` without it, to
    /// `request.paths` against its parents. With `request.apply`, write each
    /// `request.commits` entry as a new commit holding the changes `request.to` sends there,
    /// placed as `request.placement` says, in one operation. The source keeps its change ID
    /// and description, and its descendants rebase onto it.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] holding [`JjError::NoChange`], [`JjError::NoCommit`],
    /// [`JjError::EmptyCommit`] or [`JjError::ParallelWithChildren`] for a choice that names
    /// nothing, [`JjError::DraggedPath`] for a choice that parts a file from the directory
    /// that replaces it, [`JjError::RepositoryMoved`] when the repository has moved past
    /// `request.listed_at`; [`VcsError::UnknownRevision`] or [`VcsError::AmbiguousRevision`]
    /// when `request.rev` names no commit or several; [`VcsError::Immutable`]; and the errors
    /// of a write.
    pub fn split(&mut self, request: &SplitRequest<'_>) -> Result<Split, VcsError> {
        let repo_paths = request
            .paths
            .iter()
            .map(|path| {
                RepoPathBuf::from_relative_path(path)
                    .map_err(|_| VcsError::OutsideRepository(path.clone()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let revsets = self.revsets()?;
        let (rewrite, found) = self.rewrite_with(&revsets, !request.apply, |this, repo| {
            if let Some(op) = request.listed_at {
                this.check_at_operation(
                    op,
                    "checking the listing's operation",
                    JjError::RepositoryMoved,
                )?;
            }
            let operation = this.repo.op_id().hex();
            let working_copy = this.working_copy_commit_in(repo)?;
            let source = match request.rev {
                Some(rev) => this.one_commit(repo, rev, &revsets)?,
                None => working_copy.clone(),
            };
            let is_working_copy = source.id() == working_copy.id();
            let children = this.evaluate(
                repo,
                &format!("children({})", source.id().hex()),
                &Revsets::default(),
            )?;
            let parent_tree = source
                .parent_tree(repo.index())
                .block_on()
                .map_err(backend("merging the parents"))?;
            let matcher: Box<dyn Matcher> = if repo_paths.is_empty() {
                Box::new(EverythingMatcher)
            } else {
                Box::new(PrefixMatcher::new(&repo_paths))
            };
            let (paths, mut items, skipped) =
                this.changes(&parent_tree, &source.tree(), matcher.as_ref())?;
            choose(&mut items, request)?;
            if request.apply && request.placement == Placement::Parallel && !children.is_empty() {
                let name = if is_working_copy {
                    WORKING_COPY.to_owned()
                } else {
                    this.change_info(&source)?.id(vcs::IdKind::Change).to_owned()
                };
                return Err(backend("splitting in parallel")(JjError::ParallelWithChildren(name)));
            }
            let mut written = Vec::new();
            if request.apply {
                written = write(repo, &source, &parent_tree, &paths, &items, request)?;
            }
            let changes = describe(&paths, &items, request);
            let mutated = Mutated {
                description: DESCRIPTION.to_owned(),
                target: source.clone(),
                path: None,
                roots: vec![source.clone()],
            };
            let found = (operation, source, is_working_copy, children, changes, skipped, written);
            Ok((mutated, found))
        })?;
        let (operation, source, working_copy, children, changes, skipped, written) = found;
        let parents = source
            .parent_ids()
            .iter()
            .map(|id| {
                let commit =
                    self.repo.store().get_commit(id).map_err(backend("reading a parent"))?;
                self.change_info(&commit)
            })
            .collect::<Result<Vec<_>, VcsError>>()?;
        let commits = written
            .iter()
            .map(|id| {
                let commit =
                    self.repo.store().get_commit(id).map_err(backend("reading a new commit"))?;
                self.change_info(&commit)
            })
            .collect::<Result<Vec<_>, VcsError>>()?;
        let written_source = match &rewrite.latest {
            Some(latest) if rewrite.written => Some(self.change_info(&self.commit_by_id(latest)?)?),
            _ => None,
        };
        Ok(Split {
            operation,
            source: self.change_info(&source)?,
            source_id: crate::commit_id(source.id()),
            working_copy,
            parents,
            has_children: !children.is_empty(),
            changes,
            skipped,
            commits,
            written_source,
            rewrite,
        })
    }

    /// The working-copy commit in `repo`.
    fn working_copy_commit_in(&self, repo: &MutableRepo) -> Result<Commit, VcsError> {
        let id = repo
            .view()
            .get_wc_commit_id(&self.workspace)
            .ok_or_else(|| VcsError::NoWorkingCopy(self.root.clone()))?;
        repo.store().get_commit(id).map_err(backend("reading @"))
    }

    /// The paths `matcher` takes that changed from `parent` to `source`, each with its
    /// changes in line order, and the paths conflicted on either side.
    fn changes(
        &self,
        parent: &MergedTree,
        source: &MergedTree,
        matcher: &dyn Matcher,
    ) -> Result<Listing, VcsError> {
        let mut paths = Vec::new();
        let mut items = Vec::new();
        let mut skipped = Vec::new();
        let mut stream = parent.diff(source, matcher);
        while let Some(entry) = stream.next().block_on() {
            let values = entry.values.map_err(backend("comparing the trees"))?;
            let shown = || Utf8PathBuf::from(entry.path.as_internal_file_string());
            let (Some(before), Some(after)) =
                (values.before.as_resolved(), values.after.as_resolved())
            else {
                let side = if values.before.as_resolved().is_none() { "the parents" } else { "@" };
                skipped.push((shown(), format!("conflicted in {side}")));
                continue;
            };
            let index = paths.len();
            let whole = |kind| Item {
                path: index,
                kind,
                ranges: None,
                lines: None,
                to: None,
                line_to: None,
            };
            let mut text = None;
            match (before, after) {
                (None, None) => continue,
                (None, Some(_)) => items.push(whole(ChangeKind::Added)),
                (Some(_), None) => items.push(whole(ChangeKind::Deleted)),
                (
                    Some(TreeValue::File { id: left_id, executable: left_exec, copy_id }),
                    Some(TreeValue::File { id: right_id, executable: right_exec, .. }),
                ) => {
                    let left = self.read_file(&entry.path, left_id)?;
                    let right = self.read_file(&entry.path, right_id)?;
                    if is_binary(&left) || is_binary(&right) {
                        items.push(whole(ChangeKind::Binary));
                    } else {
                        // One ID is one content: a diff costs memory for each line and
                        // finds nothing.
                        let hunks: Vec<RangePair> = if left_id == right_id {
                            Vec::new()
                        } else {
                            ContentDiff::by_line([&left, &right])
                                .hunk_ranges()
                                .filter(|hunk| hunk.kind == DiffHunkKind::Different)
                                .map(|hunk| (hunk.ranges[0].clone(), hunk.ranges[1].clone()))
                                .collect()
                        };
                        let mut counters = [LineCounter::new(&left), LineCounter::new(&right)];
                        items.extend(hunks.into_iter().map(|ranges| {
                            let lines =
                                [counters[0].lines(&ranges.0), counters[1].lines(&ranges.1)];
                            Item {
                                ranges: Some(ranges),
                                lines: Some(lines),
                                ..whole(ChangeKind::Hunk)
                            }
                        }));
                        if left_exec != right_exec {
                            items.push(whole(ChangeKind::Mode));
                        }
                        text = Some(TextFile {
                            left,
                            right,
                            executable: [*left_exec, *right_exec],
                            copy_id: copy_id.clone(),
                        });
                    }
                }
                (Some(_), Some(_)) => items.push(whole(ChangeKind::Other)),
            }
            paths.push(PathChange {
                path: entry.path,
                before: before.clone(),
                after: after.clone(),
                text,
            });
        }
        Ok((paths, items, skipped))
    }
}

/// Apply `request.to` to `items`, refusing a choice that names nothing, and, for a write, a
/// commit that takes no change.
fn choose(items: &mut [Item], request: &SplitRequest<'_>) -> Result<(), VcsError> {
    let refuse = |error| backend("choosing the changes")(error);
    let (changes, commits) = (items.len(), request.commits.len());
    for &(change, commit) in request.to {
        let item = change
            .checked_sub(1)
            .and_then(|index| items.get_mut(index))
            .ok_or_else(|| refuse(JjError::NoChange { change, count: changes }))?;
        if !(1..=commits).contains(&commit) {
            return Err(refuse(JjError::NoCommit { commit, count: commits }));
        }
        item.to = Some(commit);
    }
    for choice in request.lines {
        let change = choice.change;
        let item = change
            .checked_sub(1)
            .and_then(|index| items.get_mut(index))
            .ok_or_else(|| refuse(JjError::NoChange { change, count: changes }))?;
        assign_lines(choice, item.lines.as_ref(), item.to, &mut item.line_to, commits)
            .map_err(refuse)?;
    }
    if request.apply
        && let Some(empty) =
            (1..=commits).find(|k| !items.iter().any(|item| item.targets().any(|t| t == Some(*k))))
    {
        return Err(refuse(JjError::EmptyCommit(empty)));
    }
    Ok(())
}

/// The commit of each line of a hunk, removed lines then added lines: none for a line that
/// stays in the source.
pub(crate) type LineTargets = [Vec<Option<usize>>; 2];

/// Check `choice` against the line ranges of its change, `hunk` (none for a change that is
/// not a hunk), and the `commits` new commits. Then send its lines into its commit in
/// `line_to`, which starts with each line of the hunk at `to`.
pub(crate) fn assign_lines(
    choice: &LineTo,
    hunk: Option<&[Range<usize>; 2]>,
    to: Option<usize>,
    line_to: &mut Option<LineTargets>,
    commits: usize,
) -> Result<(), JjError> {
    let (change, side) = (choice.change, choice.side.name());
    let hunk = hunk.ok_or(JjError::NotAHunk(change))?;
    let index = usize::from(choice.side == LineSide::Added);
    let held = &hunk[index];
    if choice.lines.is_empty() {
        return Err(JjError::NoLines { change, side });
    }
    if let Some(line) =
        [choice.lines.start, choice.lines.end - 1].into_iter().find(|line| !held.contains(line))
    {
        return Err(JjError::NoLine { change, side, line: line + 1 });
    }
    if !(1..=commits).contains(&choice.commit) {
        return Err(JjError::NoCommit { commit: choice.commit, count: commits });
    }
    let sides = line_to.get_or_insert_with(|| hunk.clone().map(|lines| vec![to; lines.len()]));
    let start = choice.lines.start - held.start;
    sides[index][start..start + choice.lines.len()].fill(Some(choice.commit));
    Ok(())
}

/// Each item as the listing names it, numbered from 1.
fn describe(paths: &[PathChange], items: &[Item], request: &SplitRequest<'_>) -> Vec<SplitChange> {
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let change = &paths[item.path];
            let hunk = item.ranges.as_ref().zip(change.text.as_ref());
            let (left, right) = item.lines.clone().map(|[left, right]| (left, right)).unzip();
            SplitChange {
                number: index + 1,
                path: Utf8PathBuf::from(change.path.as_internal_file_string()),
                kind: item.kind,
                left,
                right,
                before: hunk
                    .map_or_else(Vec::new, |((left, _), text)| text.left[left.clone()].to_vec()),
                after: hunk
                    .map_or_else(Vec::new, |((_, right), text)| text.right[right.clone()].to_vec()),
                to: item.to,
                lines: request.lines.iter().filter(|l| l.change == index + 1).cloned().collect(),
            }
        })
        .collect()
}

/// Write the new commits and the source as `request.placement` says; the new commits' IDs,
/// commit 1 first.
fn write(
    repo: &mut MutableRepo,
    source: &Commit,
    parent_tree: &MergedTree,
    paths: &[PathChange],
    items: &[Item],
    request: &SplitRequest<'_>,
) -> Result<Vec<CommitId>, VcsError> {
    let mut written: Vec<CommitId> = Vec::with_capacity(request.commits.len());
    for (index, description) in request.commits.iter().enumerate() {
        let commit = index + 1;
        let parents = match (request.placement, written.last()) {
            (Placement::UnderWorkingCopy, Some(last)) => vec![last.clone()],
            _ => source.parent_ids().to_vec(),
        };
        let placement = request.placement;
        let taken = move |to: Option<usize>| match placement {
            Placement::UnderWorkingCopy => to.is_some_and(|k| k <= commit),
            Placement::Parallel => to == Some(commit),
        };
        let tree = tree_with(repo, parent_tree.clone(), paths, items, &taken, &taken)?;
        check_confined(parent_tree, &tree, paths, items, &taken)?;
        let new = repo
            .new_commit(parents, tree)
            .set_description(description.as_str())
            .write()
            .block_on()
            .map_err(backend("writing a new commit"))?;
        written.push(new.id().clone());
    }
    let staying = match request.placement {
        Placement::UnderWorkingCopy => None,
        // From the tree of the source, so that a path outside the listing keeps its value.
        Placement::Parallel => {
            let moved = |to: Option<usize>| to.is_some();
            let stays = |to: Option<usize>| to.is_none();
            let tree = tree_with(repo, source.tree(), paths, items, &moved, &stays)?;
            check_confined(&source.tree(), &tree, paths, items, &moved)?;
            Some(tree)
        }
    };
    let mut rewritten = repo.rewrite_commit(source).block_on();
    if let Some(tree) = staying {
        rewritten = rewritten.set_tree(tree);
    }
    if request.placement == Placement::UnderWorkingCopy
        && let Some(last) = written.last()
    {
        rewritten = rewritten.set_parents(vec![last.clone()]);
    }
    rewritten.write().block_on().map_err(backend("rewriting the source"))?;
    Ok(written)
}

/// `tree` with each path that has a change part `rewritten` accepts set to the parents' value
/// plus its change parts that `holds` accepts.
fn tree_with(
    repo: &MutableRepo,
    tree: MergedTree,
    paths: &[PathChange],
    items: &[Item],
    rewritten: &dyn Fn(Option<usize>) -> bool,
    holds: &dyn Fn(Option<usize>) -> bool,
) -> Result<MergedTree, VcsError> {
    let mut builder = MergedTreeBuilder::new(tree);
    for (index, change) in paths.iter().enumerate() {
        let mine: Vec<&Item> = items.iter().filter(|item| item.path == index).collect();
        if !mine.iter().any(|item| item.held(rewritten) != Held::None) {
            continue;
        }
        let held: Vec<Held> = mine.iter().map(|item| item.held(holds)).collect();
        let value = match &change.text {
            _ if held.iter().all(|h| *h == Held::None) => change.before.clone(),
            Some(text) if held.iter().any(|h| *h != Held::All) => {
                let executable = text.executable[usize::from(
                    mine.iter()
                        .zip(&held)
                        .any(|(item, h)| item.kind == ChangeKind::Mode && *h == Held::All),
                )];
                let bytes = text_with(text, &mine, holds);
                let id = repo
                    .store()
                    .write_file(&change.path, &mut bytes.as_slice())
                    .block_on()
                    .map_err(backend("writing a file of a new commit"))?;
                Some(TreeValue::File { id, executable, copy_id: text.copy_id.clone() })
            }
            _ => change.after.clone(),
        };
        builder.set_or_remove(change.path.clone(), value);
    }
    builder.write_tree().block_on().map_err(backend("writing a tree"))
}

/// The parents' text of `text` with the parts of its hunks `hunks` that `holds` takes. In a
/// hunk, that is the removed lines it does not take, then the added lines it takes
/// (`DESIGN.md` §H6). A last line without a newline gets one when a line follows it.
fn text_with(text: &TextFile, hunks: &[&Item], holds: &dyn Fn(Option<usize>) -> bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.right.len());
    let mut at = 0;
    for item in hunks {
        let Some((from, to)) = &item.ranges else { continue };
        out.extend_from_slice(&text.left[at..from.start]);
        at = from.end;
        let target = |side: usize, line: usize| {
            item.line_to.as_ref().map_or(item.to, |sides| sides[side][line])
        };
        push_hunk(&mut out, [&text.left[from.clone()], &text.right[to.clone()]], &|side, line| {
            holds(target(side, line))
        });
    }
    out.extend_from_slice(&text.left[at..]);
    out
}

/// Add to `out` the text of one hunk, `[removed, added]`, with the lines that `taken` accepts
/// by side (0 removed, 1 added) and line from 0: the removed lines it does not take, then the
/// added lines it takes (`DESIGN.md` §H6). A last line without a newline gets one when a
/// line follows it.
pub(crate) fn push_hunk(
    out: &mut Vec<u8>,
    [removed, added]: [&[u8]; 2],
    taken: &dyn Fn(usize, usize) -> bool,
) {
    let kept = lines_of(removed).enumerate().filter(|(line, _)| !taken(0, *line));
    let added = lines_of(added).enumerate().filter(|(line, _)| taken(1, *line));
    for (_, line) in kept.chain(added) {
        if out.last().is_some_and(|&byte| byte != b'\n') {
            out.push(b'\n');
        }
        out.extend_from_slice(line);
    }
}

/// The lines of `bytes`, each with its newline.
fn lines_of(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes.split_inclusive(|&byte| byte == b'\n')
}

/// Refuse a `tree` that differs from `base` at a path without a change part `rewritten`
/// accepts. A tree cannot hold a file and a directory at one path, so a write to one removes
/// the other.
fn check_confined(
    base: &MergedTree,
    tree: &MergedTree,
    paths: &[PathChange],
    items: &[Item],
    rewritten: &dyn Fn(Option<usize>) -> bool,
) -> Result<(), VcsError> {
    let chosen: HashSet<&RepoPath> = items
        .iter()
        .filter(|item| item.held(rewritten) != Held::None)
        .map(|item| paths[item.path].path.as_ref())
        .collect();
    let mut stream = base.diff(tree, &EverythingMatcher);
    while let Some(entry) = stream.next().block_on() {
        if !chosen.contains(entry.path.as_ref()) {
            let path = Utf8PathBuf::from(entry.path.as_internal_file_string());
            return Err(backend("choosing the changes")(JjError::DraggedPath(path)));
        }
    }
    Ok(())
}

/// Whether `bytes` hold a NUL byte within [`BINARY_SNIFF_BYTES`], as git tells binary files.
fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(BINARY_SNIFF_BYTES).any(|&byte| byte == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nul_byte_after_the_sniff_length_is_text() {
        let mut late = vec![b'a'; BINARY_SNIFF_BYTES];
        late.push(0);
        assert!(!is_binary(&late));
        late[BINARY_SNIFF_BYTES - 1] = 0;
        assert!(is_binary(&late));
        assert!(!is_binary(b""));
    }
}
