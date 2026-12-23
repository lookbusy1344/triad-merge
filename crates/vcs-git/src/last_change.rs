//! The latest commits that changed one path (spec §6.1, `diff --last-change`).

use std::collections::HashMap;
use std::rc::Rc;

use camino::Utf8Path;
use gix::ObjectId;
use gix::objs::tree::EntryMode;
use vcs::VcsError;

use crate::{GitRepository, backend};

/// What a commit's tree holds at the path; none without an entry.
type Entry = Option<(EntryMode, ObjectId)>;

/// The latest changes at or under a commit, none an ancestor of another. The commits between
/// two changes share one list.
type Changes = Rc<[ObjectId]>;

/// A commit of the walk. A history is too deep to walk by recursion.
enum Step {
    /// Compare the commit with its parents.
    Visit(ObjectId, Entry),
    /// Take the changes of the parents, which the walk has found.
    Join { commit: ObjectId, entry: Entry, parents: Vec<ObjectId> },
}

impl GitRepository {
    /// The latest changes of `path` at or under `head`. A commit with one parent or none
    /// changes the path when its entry is not its parent's. A merge changes it when at most
    /// one of its branches did, and its entry is not the one that branch left. The oldest
    /// commits of a shallow clone have parents that the clone does not hold, so the walk
    /// cannot tell whether they changed the path.
    pub(crate) fn changes_under(
        &self,
        path: &Utf8Path,
        head: ObjectId,
    ) -> Result<Changes, VcsError> {
        let boundary =
            self.repo.shallow_commits().map_err(backend("reading the end of a shallow history"))?;
        let mut found: HashMap<ObjectId, Changes> = HashMap::new();
        let mut steps = vec![Step::Visit(head, self.path_entry(path, head)?)];
        while let Some(step) = steps.pop() {
            match step {
                Step::Visit(commit, _) if found.contains_key(&commit) => {}
                Step::Visit(commit, entry) => {
                    if boundary.as_ref().is_some_and(|ids| ids.binary_search(&commit).is_ok()) {
                        return Err(VcsError::ShallowHistory {
                            path: path.to_owned(),
                            commit: self.origin(commit)?.change.commit,
                        });
                    }
                    let parents = self.parent_ids(commit)?;
                    let entries = parents
                        .iter()
                        .map(|&parent| self.path_entry(path, parent))
                        .collect::<Result<Vec<_>, _>>()?;
                    let changed = match entries.as_slice() {
                        [] => entry.is_some(),
                        [parent] => *parent != entry,
                        _ => false,
                    };
                    if changed {
                        found.insert(commit, Rc::new([commit]));
                        continue;
                    }
                    let visits: Vec<Step> = parents
                        .iter()
                        .zip(entries)
                        .map(|(&parent, entry)| Step::Visit(parent, entry))
                        .collect();
                    steps.push(Step::Join { commit, entry, parents });
                    steps.extend(visits);
                }
                Step::Join { commit, entry, parents } => {
                    let below: Vec<&Changes> =
                        parents.iter().filter_map(|parent| found.get(parent)).collect();
                    let changes = match below.as_slice() {
                        [one] => Rc::clone(one),
                        _ => self.joined(path, commit, entry, &below)?,
                    };
                    found.insert(commit, changes);
                }
            }
        }
        Ok(found.remove(&head).unwrap_or_default())
    }

    /// The latest changes at `merge`, which holds `entry`, given those of its parents.
    fn joined(
        &self,
        path: &Utf8Path,
        merge: ObjectId,
        entry: Entry,
        below: &[&Changes],
    ) -> Result<Changes, VcsError> {
        let mut changes: Vec<ObjectId> =
            below.iter().flat_map(|changes| changes.iter().copied()).collect();
        changes.sort_unstable();
        changes.dedup();
        let latest = self.without_ancestors(&changes)?;
        let merged = match latest.as_slice() {
            [] => None,
            [change] => self.path_entry(path, *change)?,
            _ => return Ok(latest.into()),
        };
        Ok(if merged == entry { latest.into() } else { Rc::new([merge]) })
    }

    /// `commits`, each named once, without those that are an ancestor of another.
    fn without_ancestors(&self, commits: &[ObjectId]) -> Result<Vec<ObjectId>, VcsError> {
        let mut latest = Vec::with_capacity(commits.len());
        for &commit in commits {
            let mut others = commits.iter().filter(|&&other| other != commit);
            let under_another =
                others.try_fold(false, |under, &other| -> Result<bool, VcsError> {
                    Ok(under || self.is_ancestor(commit, other)?)
                })?;
            if !under_another {
                latest.push(commit);
            }
        }
        Ok(latest)
    }

    fn is_ancestor(&self, commit: ObjectId, of: ObjectId) -> Result<bool, VcsError> {
        let bases =
            self.repo.merge_bases_many(commit, &[of]).map_err(backend("finding a merge base"))?;
        Ok(bases.iter().any(|base| base.detach() == commit))
    }

    fn parent_ids(&self, commit: ObjectId) -> Result<Vec<ObjectId>, VcsError> {
        let commit = self.repo.find_commit(commit).map_err(backend("reading a commit"))?;
        Ok(commit.parent_ids().map(gix::Id::detach).collect())
    }

    fn path_entry(&self, path: &Utf8Path, commit: ObjectId) -> Result<Entry, VcsError> {
        let entry = self
            .tree_of(commit)?
            .lookup_entry_by_path(path.as_std_path())
            .map_err(backend("finding a path in a tree"))?;
        Ok(entry.map(|entry| (entry.mode(), entry.object_id())))
    }
}
