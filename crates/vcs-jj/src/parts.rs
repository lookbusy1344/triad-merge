//! The changes of a commit, a part of which goes to another commit or away: `jj squash -i` and
//! `jj restore -i`, for a window in which the user selects the part.

use std::collections::{BTreeMap, HashSet};

use camino::{Utf8Path, Utf8PathBuf};
use futures::StreamExt as _;
use jj_lib::backend::{CopyId, MergedTreeValue, TreeValue};
use jj_lib::commit::Commit;
use jj_lib::matchers::EverythingMatcher;
use jj_lib::merged_tree::MergedTree;
use jj_lib::merged_tree_builder::MergedTreeBuilder;
use jj_lib::repo::{MutableRepo, Repo as _};
use jj_lib::repo_path::{RepoPath, RepoPathBuf};
use jj_lib::rewrite::{CommitWithSelection, SquashedCommit, squash_commits};
use jj_lib::store::Store;
use pollster::FutureExt as _;
use vcs::{ChangeInfo, VcsError};

use crate::absorb::check_written;
use crate::native::{Mutated, Rewrite, current};
use crate::split::confined;
use crate::{JjRepository, backend};

/// The operations that the writes record.
const MOVE_DESCRIPTION: &str = "move changes in triad";
const RESTORE_DESCRIPTION: &str = "restore changes in triad";

/// Why a write of a part writes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PartsError {
    /// The commit or its parents have other content than the caller read.
    #[error("the changes of the commit are different now; nothing is written")]
    ChangesMoved,
    /// The source and the destination are the same commit.
    #[error("the source and the destination are the same commit")]
    SameCommit,
}

/// One version of a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathVersion {
    Absent,
    File {
        bytes: Vec<u8>,
        executable: bool,
    },
    /// A symbolic link and the path that it holds.
    Link(String),
}

/// Why a changed path is not in the list. A write leaves it in the commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartSkipped {
    Conflict,
    Submodule,
    /// A version is past the size limit.
    TooLarge,
}

/// The changes of a commit against its parents, in the order of the paths.
#[derive(Debug, Clone)]
pub struct Parts {
    /// The commit with the changes.
    pub source: ChangeInfo,
    /// The commit that the changes go to. None: they go back to the content of the parents.
    pub destination: Option<ChangeInfo>,
    pub changes: Vec<(Utf8PathBuf, [PathVersion; 2])>,
    pub skipped: Vec<(Utf8PathBuf, PartSkipped)>,
    from: vcs::CommitId,
    into: Option<vcs::CommitId>,
    trees: [MergedTree; 2],
}

impl JjRepository {
    /// Read the changes of the commit `from` to `paths`, each a file or a directory from the
    /// root. Without paths, read all changes. `into` names the commit that a part goes to.
    ///
    /// # Errors
    ///
    /// [`VcsError::UnknownRevision`] and [`VcsError::AmbiguousRevision`] for a revset that names
    /// no commit or more than one; [`VcsError::Immutable`]; [`VcsError::Backend`] holding
    /// [`crate::JjError::HiddenSource`] for a hidden commit and [`PartsError::SameCommit`]; and
    /// the errors of a snapshot.
    pub fn parts(
        &mut self,
        from: &str,
        into: Option<&str>,
        paths: &[Utf8PathBuf],
    ) -> Result<Parts, VcsError> {
        let revsets = self.revsets()?;
        vcs::Repository::snapshot(self)?;
        let repo = std::sync::Arc::clone(&self.repo);
        let source = self.one_source(repo.as_ref(), from, &revsets)?;
        let destination =
            into.map(|into| self.one_source(repo.as_ref(), into, &revsets)).transpose()?;
        if destination.as_ref().is_some_and(|commit| commit.id() == source.id()) {
            return Err(backend("moving changes")(PartsError::SameCommit));
        }
        let both: Vec<Commit> = destination.iter().chain([&source]).cloned().collect();
        self.check_mutable(&both, &revsets)?;
        let trees = trees_of(repo.as_ref(), &source)?;
        let (changes, skipped) = self.versions(&trees, paths)?;
        Ok(Parts {
            source: self.change_info(&source)?,
            destination: destination.as_ref().map(|to| self.change_info(to)).transpose()?,
            changes,
            skipped,
            from: crate::commit_id(source.id()),
            into: destination.map(|commit| crate::commit_id(commit.id())),
            trees,
        })
    }

    /// Write `chosen` as the content of the listed paths, in one operation. A path that `chosen`
    /// does not name keeps its content.
    ///
    /// With a destination, the difference between the parents and `chosen` moves there, as
    /// `jj squash --from --into -i` does. A source that gives all its changes goes away, and the
    /// destination gets its description too. Without a destination, the source gets `chosen`, as
    /// `jj restore -i` does.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] holding [`PartsError::ChangesMoved`] when the source has other
    /// changes than `parts`, or [`vcs::split::SplitError::DraggedPath`] when a file and a
    /// directory at one path would remove a file that `chosen` does not name;
    /// [`VcsError::UnknownRevision`] when a change is gone and
    /// [`VcsError::AmbiguousRevision`] when it is divergent now; [`VcsError::Immutable`]; and
    /// the errors of a write.
    pub fn write_parts(
        &mut self,
        parts: &Parts,
        chosen: &[(Utf8PathBuf, PathVersion)],
    ) -> Result<Rewrite, VcsError> {
        let revsets = self.revsets()?;
        self.rewrite(&revsets, false, |this, repo| {
            let commit = |id| current(this.repo.as_ref(), &this.commit_by_id(id)?);
            let source = commit(&parts.from)?;
            let destination = parts.into.as_ref().map(commit).transpose()?;
            let roots: Vec<Commit> = destination.iter().chain([&source]).cloned().collect();
            this.check_mutable(&roots, &revsets)?;
            let [parent_tree, tree] = trees_of(repo, &source)?;
            let is_same = |now: &MergedTree, read: &MergedTree| now.tree_ids() == read.tree_ids();
            if !is_same(&parent_tree, &parts.trees[0]) || !is_same(&tree, &parts.trees[1]) {
                return Err(backend("writing the changes")(PartsError::ChangesMoved));
            }
            let Some(destination) = destination else {
                let description = RESTORE_DESCRIPTION.to_owned();
                let chosen = with_versions(repo.store(), &tree, chosen)?;
                if is_same(&chosen, &tree) {
                    return Ok(Mutated::new(source, None, Vec::new(), description));
                }
                repo.rewrite_commit(&source)
                    .block_on()
                    .set_tree(chosen)
                    .write()
                    .block_on()
                    .map_err(backend("writing the commit"))?;
                return Ok(Mutated::new(source, None, roots, description));
            };
            let selected_tree = with_versions(repo.store(), &parent_tree, chosen)?;
            let selection = CommitWithSelection { commit: source, selected_tree, parent_tree };
            move_selection(repo, &selection, &destination)?;
            Ok(Mutated::new(destination, None, roots, MOVE_DESCRIPTION.to_owned()))
        })
    }

    fn versions(
        &self,
        [before, after]: &[MergedTree; 2],
        paths: &[Utf8PathBuf],
    ) -> Result<(Changes, Skipped), VcsError> {
        let is_in =
            |path: &Utf8Path| paths.is_empty() || paths.iter().any(|at| path.starts_with(at));
        let (mut changes, mut skipped) = (Vec::new(), Vec::new());
        let mut stream = before.diff(after, &EverythingMatcher);
        while let Some(entry) = stream.next().block_on() {
            let path = Utf8PathBuf::from(entry.path.as_internal_file_string());
            if !is_in(&path) {
                continue;
            }
            let values = entry.values.map_err(backend("comparing the trees"))?;
            let read = |value| self.version(&entry.path, value);
            match (read(&values.before)?, read(&values.after)?) {
                (Ok(before), Ok(after)) => changes.push((path, [before, after])),
                (Err(why), _) | (_, Err(why)) => skipped.push((path, why)),
            }
        }
        Ok((changes, skipped))
    }

    fn version(
        &self,
        path: &RepoPath,
        value: &MergedTreeValue,
    ) -> Result<Result<PathVersion, PartSkipped>, VcsError> {
        Ok(match value.as_resolved() {
            None => Err(PartSkipped::Conflict),
            // A directory is no file. Its files are entries of their own.
            Some(None | Some(TreeValue::Tree(_))) => Ok(PathVersion::Absent),
            Some(Some(TreeValue::File { id, executable, .. })) => match self.read_file(path, id) {
                Ok(bytes) => Ok(PathVersion::File { bytes, executable: *executable }),
                Err(VcsError::Limit(_)) => Err(PartSkipped::TooLarge),
                Err(error) => return Err(error),
            },
            Some(Some(TreeValue::Symlink(id))) => {
                let target = self.repo.store().read_symlink(path, id).block_on();
                Ok(PathVersion::Link(target.map_err(backend("reading a link"))?))
            }
            Some(Some(TreeValue::GitSubmodule(_))) => Err(PartSkipped::Submodule),
        })
    }
}

type Changes = Vec<(Utf8PathBuf, [PathVersion; 2])>;
type Skipped = Vec<(Utf8PathBuf, PartSkipped)>;

/// The tree of the parents of `commit`, and its own.
fn trees_of(repo: &dyn jj_lib::repo::Repo, commit: &Commit) -> Result<[MergedTree; 2], VcsError> {
    let parents =
        commit.parent_tree(repo.index()).block_on().map_err(backend("merging the parents"))?;
    Ok([parents, commit.tree()])
}

/// `tree` with each of `versions` at its path, and no other change.
fn with_versions(
    store: &Store,
    tree: &MergedTree,
    versions: &[(Utf8PathBuf, PathVersion)],
) -> Result<MergedTree, VcsError> {
    let named = versions
        .iter()
        .map(|(path, version)| {
            let path = RepoPathBuf::from_relative_path(path)
                .map_err(|_| VcsError::OutsideRepository(path.clone()))?;
            let value = stored(store, &path, version)?;
            Ok((path, value))
        })
        .collect::<Result<Vec<_>, VcsError>>()?;
    let values: BTreeMap<_, _> = named.iter().map(|(path, value)| (path, value.clone())).collect();
    let mut builder = MergedTreeBuilder::new(tree.clone());
    for (path, value) in &values {
        let base = tree.path_value(path).block_on().map_err(backend("reading a tree"))?;
        let is_directory = matches!(base.as_resolved(), Some(Some(TreeValue::Tree(_))));
        // A removal of a directory would remove files that are not in `versions`.
        if value.is_some() || !is_directory {
            builder.set_or_remove((*path).clone(), value.clone());
        }
    }
    let written = builder.write_tree().block_on().map_err(backend("writing a tree"))?;
    check_written(&written, &values)?;
    let named: HashSet<&RepoPath> = values.keys().map(AsRef::as_ref).collect();
    confined(tree, &written, &named)?;
    Ok(written)
}

fn stored(
    store: &Store,
    path: &RepoPath,
    version: &PathVersion,
) -> Result<Option<TreeValue>, VcsError> {
    Ok(match version {
        PathVersion::Absent => None,
        PathVersion::File { bytes, executable } => {
            let id = store.write_file(path, &mut bytes.as_slice()).block_on();
            Some(TreeValue::File {
                id: id.map_err(backend("writing a file"))?,
                executable: *executable,
                copy_id: CopyId::placeholder(),
            })
        }
        PathVersion::Link(target) => {
            let id = store.write_symlink(path, target).block_on();
            Some(TreeValue::Symlink(id.map_err(backend("writing a link"))?))
        }
    })
}

fn move_selection(
    repo: &mut MutableRepo,
    selection: &CommitWithSelection,
    destination: &Commit,
) -> Result<(), VcsError> {
    let moved = squash_commits(repo, std::slice::from_ref(selection), destination, false)
        .block_on()
        .map_err(backend("moving the changes"))?;
    // Nothing is selected.
    let Some(SquashedCommit { commit_builder, abandoned_commits }) = moved else {
        return Ok(());
    };
    let texts = std::iter::once(destination).chain(&abandoned_commits).map(Commit::description);
    let texts: Vec<&str> = texts.filter(|text| !text.is_empty()).collect();
    commit_builder
        .set_description(texts.join("\n"))
        .write()
        .block_on()
        .map_err(backend("writing the destination"))?;
    Ok(())
}
