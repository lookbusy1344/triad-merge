//! `split`: the changes of a mutable commit, `@` by default, divided between new commits
//! under it or beside it (spec §7.5.6, `DESIGN.md` §I8).

use std::collections::HashSet;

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
use vcs::VcsError;

use crate::native::Mutated;
use crate::{JjError, JjRepository, Revsets, backend};
use vcs::split::{
    BINARY_REASON, ChangeKind, Held, Item, Placement, RangePair, Split, SplitChange, SplitError,
    SplitRequest, SplitState, choose, describe, is_binary, text_with,
};

/// The operation a write records.
pub(crate) const DESCRIPTION: &str = "split in triad";

/// How a refusal names the working-copy commit, as jj does.
const WORKING_COPY: &str = "@";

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
    /// [`VcsError::Backend`] holding a [`SplitError`] or [`JjError::ParallelWithChildren`]
    /// for a choice that names nothing, [`SplitError::DraggedPath`] for a choice that parts a file from the directory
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
                Some(rev) => this.one_source(repo, rev, &revsets)?,
                None => working_copy.clone(),
            };
            let is_working_copy = source.id() == working_copy.id();
            let divergent = crate::native::is_divergent(repo, &source)?;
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
            choose(&mut items, request).map_err(backend("choosing the changes"))?;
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
            let changes = listed(&paths, &items, request);
            let mutated = Mutated {
                description: DESCRIPTION.to_owned(),
                target: source.clone(),
                path: None,
                roots: vec![source.clone()],
            };
            let found = (operation, source, is_working_copy, children, changes, skipped, written);
            Ok((mutated, (found, divergent)))
        })?;
        let ((operation, source, working_copy, children, changes, skipped, written), divergent) =
            found;
        let parents = self.change_infos(self.repo.as_ref(), source.parent_ids())?;
        let commits = self.change_infos(self.repo.as_ref(), &written)?;
        let written_source = match &rewrite.latest {
            Some(latest) if rewrite.written => Some(self.change_info(&self.commit_by_id(latest)?)?),
            _ => None,
        };
        Ok(Split {
            repo: vcs::RepoKind::Jj,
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
            relist: crate::native::relist(&source, divergent, &rewrite),
            state: SplitState::of(rewrite.written, rewrite.stale),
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
            let whole = |kind| Item::whole(index, kind);
            let binary = |value: Option<&TreeValue>| match value {
                Some(TreeValue::File { id, .. }) => {
                    Ok(is_binary(&self.read_file(&entry.path, id)?))
                }
                _ => Ok::<_, VcsError>(false),
            };
            // A file in the parents, changed in place or deleted, is read once, below. Any other
            // file is read here.
            let in_place = matches!(
                (before, after),
                (Some(TreeValue::File { .. }), Some(TreeValue::File { .. }) | None)
            );
            if !in_place && (binary(before.as_ref())? || binary(after.as_ref())?) {
                skipped.push((shown(), BINARY_REASON.to_owned()));
                continue;
            }
            let mut text = None;
            match (before, after) {
                (None, None) => continue,
                (None, Some(_)) => items.push(whole(ChangeKind::Added)),
                (
                    Some(TreeValue::File { id: left_id, executable: left_exec, copy_id }),
                    right_value @ (Some(TreeValue::File { .. }) | None),
                ) => {
                    let left = self.read_file(&entry.path, left_id)?;
                    // A deleted file is a file with no lines in the source, so that its
                    // lines divide as the lines of a changed file do.
                    let (right_id, right, right_exec) = match right_value {
                        Some(TreeValue::File { id, executable, .. }) => {
                            (Some(id), self.read_file(&entry.path, id)?, executable)
                        }
                        _ => (None, Vec::new(), left_exec),
                    };
                    if is_binary(&left) || is_binary(&right) {
                        skipped.push((shown(), BINARY_REASON.to_owned()));
                        continue;
                    }
                    if right_id.is_none() && left.is_empty() {
                        items.push(whole(ChangeKind::Deleted));
                        paths.push(PathChange {
                            path: entry.path,
                            before: before.clone(),
                            after: None,
                            text: None,
                        });
                        continue;
                    }
                    // One ID is one content: a diff costs memory for each line and
                    // finds nothing.
                    let hunks: Vec<RangePair> = if right_id == Some(left_id) {
                        Vec::new()
                    } else {
                        ContentDiff::by_line([&left, &right])
                            .hunk_ranges()
                            .filter(|hunk| hunk.kind == DiffHunkKind::Different)
                            .map(|hunk| (hunk.ranges[0].clone(), hunk.ranges[1].clone()))
                            .collect()
                    };
                    items.extend(Item::hunks(index, [&left, &right], hunks));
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
                (Some(_), None) => items.push(whole(ChangeKind::Deleted)),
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

/// Each item as the listing names it.
fn listed(paths: &[PathChange], items: &[Item], request: &SplitRequest<'_>) -> Vec<SplitChange> {
    describe(items, request, &|index| {
        let change = &paths[index];
        let text = change.text.as_ref().map(|text| [&text.left[..], &text.right[..]]);
        (Utf8PathBuf::from(change.path.as_internal_file_string()), text)
    })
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
                let bytes = text_with([&text.left, &text.right], &mine, holds);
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
    confined(base, tree, &chosen)
}

/// Refuse a `tree` that differs from `base` at a path outside `chosen`, as a file that a
/// write of a directory at its path removes.
pub(crate) fn confined(
    base: &MergedTree,
    tree: &MergedTree,
    chosen: &HashSet<&RepoPath>,
) -> Result<(), VcsError> {
    let mut stream = base.diff(tree, &EverythingMatcher);
    while let Some(entry) = stream.next().block_on() {
        if !chosen.contains(entry.path.as_ref()) {
            let path = Utf8PathBuf::from(entry.path.as_internal_file_string());
            return Err(backend("choosing the changes")(SplitError::DraggedPath(path)));
        }
    }
    Ok(())
}
