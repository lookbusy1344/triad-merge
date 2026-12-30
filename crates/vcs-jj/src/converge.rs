//! The divergent changes of a repository, and the commit that replaces the copies of one
//! (`converge`, spec §7.5.7, `DESIGN.md` §I9). `jj_lib::converge` decides each value.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use camino::{Utf8Path, Utf8PathBuf};
use jj_lib::backend::{ChangeId, CommitId, MergedTreeValue, Signature, TreeValue};
use jj_lib::commit::Commit;
use jj_lib::config::ConfigGetResultExt as _;
use jj_lib::converge::{
    ConvergedAttribute, TreeIdsAndLabels, TruncatedEvolutionGraph, apply_solution, converge_change,
    remove_descendants,
};
use jj_lib::merge::Merge;
use jj_lib::merged_tree_builder::MergedTreeBuilder;
use jj_lib::object_id::ObjectId as _;
use jj_lib::repo::{MutableRepo, Repo as _};
use jj_lib::repo_path::RepoPathBuf;
use jj_lib::revset::RevsetExpression;
use jj_lib::rewrite::{RebaseOptions, RebasedCommit};
use jj_lib::store::Store;
use merge_content::digest::Digest;
use pollster::FutureExt as _;
use vcs::{ChangeInfo, Timestamp, VcsError};

use crate::listing::{self, ListedAt};
use crate::native::{
    Mutated, conflicted_paths, parse_back, revsets_from, value_at, visible_ids, visible_offsets,
};
use crate::{JjError, JjRepository, Revsets, Rewrite, backend, config};

/// jj's default of `revsets.converge`. `fixtures/oracle/jj-cli-converge.json` holds jj's.
pub const DEFAULT_CONVERGE: &str = "mutable() & divergent()";

/// The divergent changes that a revset names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Divergences {
    /// The full ID of the operation read, after the snapshot.
    pub operation: String,
    pub changes: Vec<DivergentChange>,
    /// The copies outside the revset of each change with one commit in it.
    pub skipped: Vec<Outside>,
}

/// A change with two or more commits in the revset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DivergentChange {
    /// The full change ID, in jj's reverse hex.
    pub change_id: String,
    /// The commits in the revset, in the order of their [`DivergentCopy::offset`].
    pub copies: Vec<DivergentCopy>,
    /// The other visible commits of the change.
    pub outside: Vec<Outside>,
    /// The full IDs of the other divergent changes read with this one that a copy of it
    /// descends from.
    pub over: Vec<String>,
    pub found: Found,
    /// The token that `--listed-at` takes: the first [`crate::SHORT_ID`] characters of the
    /// operation read, and a digest of the change and its copies.
    pub listing: String,
}

impl DivergentChange {
    /// `label`, which jj gives a term of a conflict of the solution, with the number of the copy
    /// that it names in place of the change ID, which all the copies share:
    /// `/0 COMMIT "summary"`. None when it names no copy.
    #[must_use]
    pub fn numbered_label(&self, label: &str) -> Option<NumberedLabel> {
        let copy = self.copies.iter().find(|copy| label.contains(&copy.conflict_label))?;
        // jj's label starts with the change ID and a space.
        let (_, commit) = copy.conflict_label.split_once(' ')?;
        let numbered = format!("/{} {commit}", copy.offset);
        let label = label.strip_prefix(COPY_PREFIX).unwrap_or(label);
        let text = label.replacen(&copy.conflict_label, &numbered, 1);
        Some(NumberedLabel { text, offset: copy.offset })
    }

    /// The values that need a choice, in the order the user makes them.
    #[must_use]
    pub fn needs(&self) -> Vec<ConvergeValue> {
        let Found { parents, description, author } = &self.found;
        open_values(parents.is_none(), description.is_none(), author.is_none())
    }
}

/// The label of a side of a conflict that a copy gives ([`DivergentChange::numbered_label`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberedLabel {
    pub text: String,
    /// The [`DivergentCopy::offset`] of the copy.
    pub offset: usize,
}

/// One commit of a [`DivergentChange`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DivergentCopy {
    pub id: vcs::CommitId,
    /// The number that jj gives the commit in its change: `CHANGE/0`.
    pub offset: usize,
    pub change: ChangeInfo,
    /// The whole description, as jj stores it.
    pub description: String,
    /// The committer's time, which `jj log` shows.
    pub time: Timestamp,
    pub author: ConvergeAuthor,
    pub parents: Vec<ChangeInfo>,
    /// The workspace's working-copy commit: jj's `@`.
    pub working_copy: bool,
    /// The local bookmarks on the commit, in name order.
    pub bookmarks: Vec<String>,
    /// The conflicted paths, in path order.
    pub conflicts: Vec<Utf8PathBuf>,
    /// What jj calls the commit in the labels of a conflict: `CHANGE COMMIT "summary"`.
    pub conflict_label: String,
    /// The solution can take the parents of this copy: it descends from no other copy.
    pub parents_allowed: bool,
}

/// The author of a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvergeAuthor {
    pub name: String,
    pub email: String,
    pub time: Timestamp,
}

/// A copy that the revset leaves out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outside {
    /// The full change ID, in jj's reverse hex.
    pub change_id: String,
    pub commit: ChangeInfo,
    /// As [`DivergentCopy::offset`].
    pub offset: usize,
    pub reason: OutsideReason,
}

/// Why a copy stays as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutsideReason {
    /// jj's `immutable()` holds it.
    Immutable,
    /// The revset does not name it.
    Revset,
}

/// The values that jj finds for the solution. None is a value that needs a choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub parents: Option<Vec<vcs::CommitId>>,
    pub description: Option<String>,
    pub author: Option<ConvergeAuthor>,
}

/// A value of the solution that the user can choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConvergeValue {
    Parents,
    Description,
    Author,
}

impl ConvergeValue {
    /// The values in the order the user chooses them: the files depend on the parents.
    pub const ALL: [Self; 3] = [Self::Parents, Self::Description, Self::Author];
}

/// Which change to converge, and how.
#[derive(Debug, Clone, Copy, Default)]
pub struct ConvergeRequest<'a> {
    /// The search space, as for [`JjRepository::divergences`].
    pub revsets: &'a [String],
    /// Only the change with this ID, of those the search space holds. None takes the one
    /// change there.
    pub change: Option<&'a str>,
    /// The copy that gives the parents, as a revset. None takes the parents that jj finds.
    pub parents_of: Option<&'a str>,
    /// None takes the description that jj finds.
    pub description: Option<DescriptionChoice<'a>>,
    /// The copy that gives the author, as a revset. None takes the author that jj finds.
    pub author_of: Option<&'a str>,
    /// The files of the solution that the user resolved or edited, in the order of the saves.
    /// The markers of a later save of a path are read against what the earlier one left.
    pub files: &'a [MergedFile<'a>],
    pub mode: ConvergeMode<'a>,
}

/// Which changes to converge in one operation ([`JjRepository::converge_all`]).
#[derive(Debug, Clone, Copy)]
pub struct ConvergeAllRequest<'a> {
    /// The search space, as for [`JjRepository::divergences`].
    pub revsets: &'a [String],
    pub changes: &'a [ChangeChoices<'a>],
    pub mode: ConvergeMode<'a>,
}

/// One change of a [`ConvergeAllRequest`], with the fields of a [`ConvergeRequest`].
#[derive(Debug, Clone, Copy)]
pub struct ChangeChoices<'a> {
    /// The full change ID.
    pub change: &'a str,
    pub parents_of: Option<&'a str>,
    pub description: Option<DescriptionChoice<'a>>,
    pub author_of: Option<&'a str>,
    pub files: &'a [MergedFile<'a>],
}

/// What [`JjRepository::converge_all`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvergedAll {
    /// In the order of the request.
    pub changes: Vec<ConvergedChange>,
    /// Its target is a copy of one change, and it lists no other copy.
    pub rewrite: Rewrite,
}

impl ConvergedAll {
    /// The report on the only change, as [`JjRepository::converge`] gives it.
    ///
    /// # Errors
    ///
    /// The value itself when it holds several changes.
    pub fn one(self) -> Result<Box<Converged>, Box<Self>> {
        let Self { changes, rewrite } = self;
        match <[ConvergedChange; 1]>::try_from(changes) {
            Ok([ConvergedChange { change, solution, .. }]) => {
                Ok(Box::new(Converged { change, solution, rewrite }))
            }
            Err(changes) => Err(Box::new(Self { changes, rewrite })),
        }
    }
}

/// One change of a [`ConvergedAll`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvergedChange {
    /// The change as it was.
    pub change: DivergentChange,
    /// The commit after all the changes converged.
    pub solution: Solution,
    /// The conflicts of the solution that a fix in another change of the request resolves, in
    /// path order.
    pub inherited: Vec<InheritedConflict>,
}

impl ConvergedChange {
    /// The conflicted paths that the user must resolve in this change, in path order.
    pub fn own_conflicts(&self) -> impl Iterator<Item = &Utf8PathBuf> {
        self.solution
            .conflicts
            .iter()
            .filter(|&path| self.inherited.iter().all(|one| one.path != *path))
    }
}

/// A conflict that a solution holds with the same sides and bases as the solution of a change
/// below it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InheritedConflict {
    pub path: Utf8PathBuf,
    /// The full ID of the lowest change that holds it.
    pub from: String,
}

/// A file of the solution, with the text that replaces what jj merged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergedFile<'a> {
    /// Relative to the repository's root.
    pub path: &'a Utf8Path,
    /// Conflict markers that jj reads back stay a conflict where jj left one. Content without
    /// text deletes the file where a side of that conflict does.
    pub content: &'a [u8],
    pub marker_length: usize,
}

/// The choices of `converge --review`, on one change of an earlier listing.
#[derive(Debug, Clone, Copy)]
pub struct ProposalRequest<'a> {
    /// The search space, as for [`JjRepository::divergences`].
    pub revsets: &'a [String],
    /// The [`DivergentChange::listing`] of the change.
    pub listed_at: &'a str,
    /// The copy that gives each value, as a revset. None leaves the value to jj or to the
    /// user.
    pub parents_of: Option<&'a str>,
    pub description_of: Option<&'a str>,
    pub author_of: Option<&'a str>,
}

/// A [`ProposalRequest`] that a window can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvergeProposal {
    /// The one change of the proposal.
    pub listed: Divergences,
    /// The copy that gives each value.
    pub parents: Option<vcs::CommitId>,
    pub description: Option<vcs::CommitId>,
    pub author: Option<vcs::CommitId>,
}

/// The description of a solution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DescriptionChoice<'a> {
    /// That of a copy, as a revset.
    Of(&'a str),
    /// This text, whole.
    Text(&'a str),
}

/// Whether a converge writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConvergeMode<'a> {
    /// Build the solution and report it, and publish nothing.
    #[default]
    DryRun,
    Write,
    /// Write only while the repository is at the [`Rewrite::operation`] of a dry run.
    WriteAt(&'a str),
}

/// What [`JjRepository::converge`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConvergeOutcome {
    /// The revset names no divergent change. Nothing is written.
    NoDivergence(Divergences),
    /// jj finds no value for each of `needs`, and the request gives none. Nothing is written.
    NeedsChoice {
        operation: String,
        change: Box<DivergentChange>,
        needs: Vec<ConvergeValue>,
    },
    Converged(Box<Converged>),
}

/// A change with one commit in place of its copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converged {
    /// The change as it was.
    pub change: DivergentChange,
    pub solution: Solution,
    /// Its target is the first copy, and it lists no other copy.
    pub rewrite: Rewrite,
}

/// The commit that replaces the copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Solution {
    /// After a dry run, only the store holds this commit.
    pub id: vcs::CommitId,
    pub change: ChangeInfo,
    pub description: String,
    pub parents: Vec<ChangeInfo>,
    pub author: ConvergeAuthor,
    /// The conflicted paths, in path order.
    pub conflicts: Vec<Utf8PathBuf>,
}

impl JjRepository {
    /// Replace the copies of the one divergent change in `request.revsets` with one commit,
    /// as `jj converge` does, after a snapshot of the working copy. The descendants of each
    /// copy rebase onto it, and the bookmarks of the copies and `@` move to it.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] holding [`JjError::SeveralDivergent`] for more than one
    /// divergent change, [`JjError::NotACopy`] for a choice that names no copy or several
    /// commits, [`JjError::CopyDescends`] for the parents of a copy that is a descendant of
    /// another, [`JjError::ChangedSincePreview`] for a [`ConvergeMode::WriteAt`] of an
    /// operation that is not the last, and [`JjError::ChangedDuringWrite`] for an operation
    /// that another program writes during the converge. [`VcsError::Immutable`] for a copy or
    /// a descendant that jj does not rewrite. The errors of [`JjRepository::divergences`] and
    /// of a write
    /// ([`JjRepository::write_conflict`]).
    pub fn converge(&mut self, request: &ConvergeRequest<'_>) -> Result<ConvergeOutcome, VcsError> {
        let search =
            Search { change: request.change.map(str::to_owned), ..self.search(request.revsets)? };
        let dry_run = request.mode == ConvergeMode::DryRun;
        let (rewrite, step) = self.rewrite_with(&search.revsets, dry_run, |this, repo| {
            this.converge_in(repo, request, &search)
        })?;
        Ok(match step {
            Step::Nothing(outcome) => outcome,
            Step::Solved(solved) => {
                let (change, solution) = *solved;
                let converged = Converged { change, solution, rewrite };
                ConvergeOutcome::Converged(Box::new(converged))
            }
        })
    }

    /// Replace the copies of each change of `request` with one commit, all in one operation,
    /// after a snapshot of the working copy. A solution over the solution of another change of
    /// `request` rebases onto it. Its files are those that the user sees after that rebase.
    ///
    /// None when a change is not divergent now, or has a value that needs a choice. Nothing is
    /// then written.
    ///
    /// # Errors
    ///
    /// As [`JjRepository::converge`], and [`JjError::CrossedChanges`] for two changes that each
    /// have a copy that descends from the other.
    pub fn converge_all(
        &mut self,
        request: &ConvergeAllRequest<'_>,
    ) -> Result<Option<ConvergedAll>, VcsError> {
        let search = self.search(request.revsets)?;
        let dry_run = request.mode == ConvergeMode::DryRun;
        let (rewrite, changes) = self.rewrite_with(&search.revsets, dry_run, |this, repo| {
            this.converge_all_in(repo, request, &search)
        })?;
        Ok(changes.map(|changes| ConvergedAll { changes, rewrite }))
    }

    fn converge_all_in(
        &self,
        repo: &mut MutableRepo,
        request: &ConvergeAllRequest<'_>,
        search: &Search,
    ) -> Result<(Mutated, Option<Vec<ConvergedChange>>), VcsError> {
        self.check_at_preview(request.mode)?;
        let named = self.named_changes(search)?;
        let Some(planned) = self.planned(request, &named, search)? else {
            return Ok((self.unchanged()?, None));
        };
        let Some(first) = planned.first().and_then(|plan| plan.copies.first()) else {
            return Ok((self.unchanged()?, None));
        };
        let order = children_first(&planned)?;
        let mut moves = Moves::default();
        let mut solutions = HashMap::new();
        for plan in order.iter().filter_map(|&at| planned.get(at)) {
            let visible = visible_ids(repo, plan.change_id())?;
            if plan.copies.iter().any(|copy| !visible.contains(copy.id())) {
                return Err(backend(DOING)(JjError::CrossedChanges(plan.change.change_id.clone())));
            }
            let solution = plan.apply(repo)?;
            moves.rebase_descendants(repo)?;
            solutions.insert(plan.change_id(), solution);
        }
        // The user fixed the files of the rebased solution, so they go in after the rebase.
        for plan in order.iter().rev().filter_map(|&at| planned.get(at)) {
            if !plan.change.over.is_empty() && !plan.files.is_empty() {
                let solution = moves.solution(repo, &solutions, plan)?;
                let tree = TreeIdsAndLabels::new(solution.tree());
                let tree = with_files(repo.store(), tree, plan.files)?.to_merged_tree(repo.store());
                let fixed = repo
                    .rewrite_commit(&solution)
                    .block_on()
                    .set_tree(tree)
                    .write()
                    .block_on()
                    .map_err(backend("writing a merged file"))?;
                moves.0.insert(solution.id().clone(), fixed.id().clone());
                moves.rebase_descendants(repo)?;
            }
        }
        let copies = || planned.iter().flat_map(|plan| plan.copies);
        let description = match planned.as_slice() {
            [one] => {
                let solution = self.change_info(&moves.solution(repo, &solutions, one)?)?;
                format!("converge {} in triad", solution.id(vcs::IdKind::Change))
            }
            several => format!("converge {} changes in triad", several.len()),
        };
        let mutated = Mutated {
            target: first.clone(),
            path: None,
            roots: copies().cloned().collect(),
            replaced: copies().skip(1).cloned().collect(),
            description,
        };
        let solved = planned
            .iter()
            .map(|plan| moves.solution(repo, &solutions, plan))
            .collect::<Result<Vec<_>, _>>()?;
        let lowest_first: Vec<&Commit> =
            order.iter().rev().filter_map(|&at| solved.get(at)).collect();
        let changes = planned
            .iter()
            .zip(&solved)
            .map(|(plan, commit)| {
                let solution = self.solution(commit)?;
                let inherited = inherited(repo, commit, &solution.conflicts, &lowest_first)?;
                Ok(ConvergedChange { change: plan.change.clone(), solution, inherited })
            })
            .collect::<Result<_, VcsError>>()?;
        Ok((mutated, Some(changes)))
    }

    /// The solution of each change of `request`, over the parents that the repository has.
    /// None when a change is not divergent or needs a choice.
    fn planned<'a>(
        &self,
        request: &ConvergeAllRequest<'a>,
        named: &'a [Vec<Commit>],
        search: &Search,
    ) -> Result<Option<Vec<Planned<'a>>>, VcsError> {
        let copies_of = |id: &str| {
            named
                .iter()
                .map(Vec::as_slice)
                .filter(|copies| copies.len() > 1)
                .find(|copies| copies.iter().any(|copy| copy.change_id().reverse_hex() == id))
        };
        let Some(asked) = request
            .changes
            .iter()
            .map(|asked| Some((asked, copies_of(asked.change)?)))
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(None);
        };
        let mut planned = Vec::with_capacity(asked.len());
        for (one, copies) in &asked {
            let Some(first) = copies.first() else { return Ok(None) };
            self.check_mutable(copies, &search.revsets)?;
            let outside = self.outside(first, copies, &search.revsets)?;
            let evolution = self.evolution(first, copies)?;
            let over = self.over(copies, asked.iter().map(|(_, below)| *below))?;
            let change = DivergentChange {
                over,
                ..self.divergent_change(first, copies, outside, &evolution)?
            };
            let Evolution { graph, values } = evolution;
            let choices = ConvergeRequest {
                parents_of: one.parents_of,
                description: one.description,
                author_of: one.author_of,
                ..ConvergeRequest::default()
            };
            let values = self.chosen_values(&choices, &change, copies, values, &search.revsets)?;
            let Values { parents: Some(parents), description: Some(text), author: Some(author) } =
                values
            else {
                return Ok(None);
            };
            let mut tree = solution_tree(&graph, &parents, &author)?;
            if change.over.is_empty() {
                tree = with_files(self.repo.store(), tree, one.files)?;
            }
            let files = one.files;
            planned.push(Planned { change, copies, parents, text, author, tree, files });
        }
        Ok(Some(planned))
    }

    /// The full IDs of the changes of `others`, each a list of copies, that one of `copies`
    /// descends from.
    fn over<'a>(
        &self,
        copies: &[Commit],
        others: impl Iterator<Item = &'a [Commit]>,
    ) -> Result<Vec<String>, VcsError> {
        let id = |copies: &[Commit]| copies.first().map(|copy| copy.change_id().reverse_hex());
        let own = id(copies);
        let mut over = Vec::new();
        for below in others {
            if let Some(other) = id(below).filter(|other| Some(other) != own.as_ref())
                && self.descends(copies, below)?
            {
                over.push(other);
            }
        }
        Ok(over)
    }

    /// Whether one of `copies` is a descendant of one of `below`.
    fn descends(&self, copies: &[Commit], below: &[Commit]) -> Result<bool, VcsError> {
        for (copy, low) in copies.iter().flat_map(|copy| below.iter().map(move |low| (copy, low))) {
            let index = self.repo.index();
            if index
                .is_ancestor(low.id(), copy.id())
                .block_on()
                .map_err(backend("reading the history"))?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Write the solution of the one change that `search` finds into `repo`.
    fn converge_in(
        &self,
        repo: &mut MutableRepo,
        request: &ConvergeRequest<'_>,
        search: &Search,
    ) -> Result<(Mutated, Step), VcsError> {
        self.check_at_preview(request.mode)?;
        let named = self.named_changes(search)?;
        let Some(copies @ [first, others @ ..]) = one_divergent(&named)? else {
            return self.nothing(ConvergeOutcome::NoDivergence(self.listed(&named, search)?));
        };
        self.check_mutable(copies, &search.revsets)?;
        let outside = self.outside(first, copies, &search.revsets)?;
        let evolution = self.evolution(first, copies)?;
        let change = self.divergent_change(first, copies, outside, &evolution)?;
        let Evolution { graph, values } = evolution;
        let values = self.chosen_values(request, &change, copies, values, &search.revsets)?;
        let needs = values.needs();
        let Values { parents: Some(parents), description: Some(text), author: Some(signature) } =
            values
        else {
            let operation = self.repo.op_id().hex();
            let change = Box::new(change);
            return self.nothing(ConvergeOutcome::NeedsChoice { operation, change, needs });
        };
        let tree = solution_tree(&graph, &parents, &signature)?;
        let tree = with_files(repo.store(), tree, request.files)?;
        let ids = copies.iter().map(|copy| copy.id().clone()).collect();
        let change_id = first.change_id().clone();
        let (solution, _) = apply_solution(signature, text, parents, tree, change_id, &ids, repo)
            .block_on()
            .map_err(backend(DOING))?;
        let solution = self.solution(&solution)?;
        let mutated = Mutated {
            target: first.clone(),
            path: None,
            roots: copies.to_vec(),
            replaced: others.to_vec(),
            description: format!("converge {} in triad", solution.change.id(vcs::IdKind::Change)),
        };
        Ok((mutated, Step::Solved(Box::new((change, solution)))))
    }

    /// `found`, with the values that `request` takes from `copies` or gives.
    fn chosen_values(
        &self,
        request: &ConvergeRequest<'_>,
        change: &DivergentChange,
        copies: &[Commit],
        found: Values,
        revsets: &Revsets,
    ) -> Result<Values, VcsError> {
        let copy = |named: &str| self.chosen_copy(named, change, copies, revsets);
        let parents = request.parents_of.map(|named| {
            let (chosen, reported) = copy(named)?;
            if reported.parents_allowed {
                Ok(chosen.parent_ids().to_vec())
            } else {
                Err(backend(DOING)(JjError::CopyDescends(named.to_owned())))
            }
        });
        let description = request.description.map(|choice| match choice {
            DescriptionChoice::Of(named) => {
                copy(named).map(|(chosen, _)| chosen.description().to_owned())
            }
            DescriptionChoice::Text(text) => Ok(text.to_owned()),
        });
        let author =
            request.author_of.map(|named| copy(named).map(|(chosen, _)| chosen.author().clone()));
        Ok(Values {
            parents: parents.transpose()?.or(found.parents),
            description: description.transpose()?.or(found.description),
            author: author.transpose()?.or(found.author),
        })
    }

    /// The one of `copies` that the revset `named` names, with its report in `change`.
    fn chosen_copy<'a>(
        &self,
        named: &str,
        change: &'a DivergentChange,
        copies: &'a [Commit],
        revsets: &Revsets,
    ) -> Result<(&'a Commit, &'a DivergentCopy), VcsError> {
        let commit = match self.one_commit(self.repo.as_ref(), named, revsets) {
            Err(VcsError::AmbiguousRevision(_)) => None,
            found => Some(found?),
        };
        if let Some(commit) = &commit {
            self.check_visible(std::slice::from_ref(commit))?;
        }
        commit
            .and_then(|commit| {
                let id = commit.id().hex();
                let copy = copies.iter().find(|copy| copy.id() == commit.id())?;
                Some((copy, change.copies.iter().find(|copy| copy.id.as_str() == id)?))
            })
            .ok_or_else(|| {
                backend(DOING)(JjError::NotACopy {
                    copy: named.to_owned(),
                    change: change.change_id.clone(),
                })
            })
    }

    /// A transaction that writes nothing and gives `outcome`.
    fn nothing(&self, outcome: ConvergeOutcome) -> Result<(Mutated, Step), VcsError> {
        Ok((self.unchanged()?, Step::Nothing(outcome)))
    }

    /// What a transaction that writes nothing changed.
    fn unchanged(&self) -> Result<Mutated, VcsError> {
        Ok(Mutated::new(self.working_copy_commit()?, None, Vec::new(), String::new()))
    }

    /// Refuse a write when the repository moved after its preview.
    fn check_at_preview(&self, mode: ConvergeMode<'_>) -> Result<(), VcsError> {
        match mode {
            ConvergeMode::WriteAt(previewed) => self.check_at_operation(
                previewed,
                "checking the preview's operation",
                JjError::ChangedSincePreview,
            ),
            ConvergeMode::DryRun | ConvergeMode::Write => Ok(()),
        }
    }

    fn solution(&self, commit: &Commit) -> Result<Solution, VcsError> {
        Ok(Solution {
            id: crate::commit_id(commit.id()),
            change: self.change_info(commit)?,
            description: commit.description().to_owned(),
            parents: self.change_infos(self.repo.as_ref(), commit.parent_ids())?,
            author: author(commit.author()),
            conflicts: conflicted_paths(commit)?,
        })
    }
}

impl JjRepository {
    /// The divergent changes among the commits that any of `revsets` names, after a snapshot
    /// of the working copy. With no revset: jj's `revsets.converge`, by default
    /// [`DEFAULT_CONVERGE`].
    ///
    /// # Errors
    ///
    /// [`VcsError::UnknownRevision`] and [`VcsError::AmbiguousRevision`] as for
    /// [`vcs::Repository::commits`]; the errors of a snapshot; and [`VcsError::Backend`]
    /// holding [`JjError::HiddenSource`] for a hidden commit, or when the config, the
    /// history or the evolog cannot be read.
    pub fn divergences(&mut self, revsets: &[String]) -> Result<Divergences, VcsError> {
        let search = self.search(revsets)?;
        vcs::Repository::snapshot(self)?;
        self.listed(&self.named_changes(&search)?, &search)
    }

    /// The one divergent change in `request.revsets`, with the copies that `request` chooses,
    /// after a snapshot of the working copy. Writes nothing.
    ///
    /// # Errors
    ///
    /// [`VcsError::Backend`] holding [`JjError::NotListingToken`] for a `listed_at` that is no
    /// token, [`JjError::DivergencesMoved`] when the repository has moved past it, and
    /// [`JjError::ListingChanged`] when it names another change or other copies. The refusals
    /// of [`JjRepository::converge`] for the change and for each choice.
    pub fn converge_proposal(
        &mut self,
        request: &ProposalRequest<'_>,
    ) -> Result<ConvergeProposal, VcsError> {
        let listed_at =
            ListedAt::parse(request.listed_at).map_err(backend("reading --listed-at"))?;
        let search = self.search(request.revsets)?;
        vcs::Repository::snapshot(self)?;
        self.check_at_operation(
            listed_at.operation,
            "checking the listing's operation",
            JjError::DivergencesMoved,
        )?;
        let named = self.named_changes(&search)?;
        let other =
            || backend("checking the listing")(JjError::ListingChanged(listed_at.token.to_owned()));
        let copies = one_divergent(&named)?.ok_or_else(other)?;
        let listed = self.listed(&named, &search)?;
        let [change] = listed.changes.as_slice() else { return Err(other()) };
        listed_at.agrees(&digest(change)).map_err(backend("checking the listing"))?;
        self.check_mutable(copies, &search.revsets)?;
        let chosen = |named: Option<&str>, parents: bool| {
            let Some(named) = named else { return Ok(None) };
            let (_, copy) = self.chosen_copy(named, change, copies, &search.revsets)?;
            if parents && !copy.parents_allowed {
                return Err(backend(DOING)(JjError::CopyDescends(named.to_owned())));
            }
            Ok(Some(copy.id.clone()))
        };
        let parents = chosen(request.parents_of, true)?;
        let description = chosen(request.description_of, false)?;
        let author = chosen(request.author_of, false)?;
        Ok(ConvergeProposal { listed, parents, description, author })
    }

    /// What `revsets` ask for, with the user's aliases.
    fn search(&self, revsets: &[String]) -> Result<Search, VcsError> {
        let env = self.access.config.clone().unwrap_or_else(config::ConfigEnv::from_process);
        let settings = config::load(&env, self.root.as_std_path())
            .map_err(backend("reading jj's config"))?
            .settings;
        let revset = match revsets {
            [] => settings
                .config()
                .get::<String>(CONVERGE_SETTING)
                .optional()
                .map_err(backend("reading revsets.converge"))?
                .unwrap_or_else(|| DEFAULT_CONVERGE.to_owned()),
            // As the user wrote it, so an error names it.
            [one] => one.clone(),
            several => format!("({})", several.join(") | (")),
        };
        Ok(Search { revset, change: None, revsets: revsets_from(&settings)? })
    }

    /// Refuse `copies`, commits of one change, when one of them is hidden, as a commit ID can
    /// name it. A solution that replaces it would leave the visible commit of the change.
    fn check_visible(&self, copies: &[Commit]) -> Result<(), VcsError> {
        let Some(first) = copies.first() else { return Ok(()) };
        let visible = visible_ids(self.repo.as_ref(), first.change_id())?;
        match copies.iter().find(|copy| !visible.contains(copy.id())) {
            Some(hidden) => Err(backend(DOING)(JjError::HiddenSource(hidden.id().hex()))),
            None => Ok(()),
        }
    }

    /// The commits that `search` names at the operation the repository is at, one list for
    /// each change, children first.
    fn named_changes(&self, search: &Search) -> Result<Vec<Vec<Commit>>, VcsError> {
        let mut named: Vec<Vec<Commit>> = Vec::new();
        let mut places: HashMap<ChangeId, usize> = HashMap::new();
        // The revset `change_id(X)` finds visible commits only, so the filter is here.
        let mut seen = HashSet::new();
        for commit in self.evaluate_named(self.repo.as_ref(), &search.revset, &search.revsets)? {
            let other = |change: &String| *change != commit.change_id().reverse_hex();
            if search.change.as_ref().is_some_and(other) {
                continue;
            }
            if !seen.insert(commit.id().clone()) {
                continue;
            }
            let place = *places.entry(commit.change_id().clone()).or_insert(named.len());
            match named.get_mut(place) {
                Some(copies) => copies.push(commit),
                None => named.push(vec![commit]),
            }
        }
        for copy in &named {
            self.check_visible(copy)?;
        }
        Ok(named)
    }

    /// The report on `named`, the commits of each change that `search` finds. Each change is
    /// before the changes in its [`DivergentChange::over`].
    fn listed(&self, named: &[Vec<Commit>], search: &Search) -> Result<Divergences, VcsError> {
        let mut changes = Vec::new();
        let mut skipped = Vec::new();
        for copies in named {
            let Some(first) = copies.first() else { continue };
            let outside = self.outside(first, copies, &search.revsets)?;
            if copies.len() > 1 {
                let evolution = self.evolution(first, copies)?;
                let divergent = named.iter().map(Vec::as_slice).filter(|below| below.len() > 1);
                changes.push(DivergentChange {
                    over: self.over(copies, divergent)?,
                    ..self.divergent_change(first, copies, outside, &evolution)?
                });
            } else {
                skipped.extend(outside);
            }
        }
        // Changes that descend from each other have no order, and keep that of the revset.
        let mut ordered = Vec::with_capacity(changes.len());
        while !changes.is_empty() {
            ordered.push(changes.remove(topmost(&changes.iter()).unwrap_or(0)));
        }
        Ok(Divergences { operation: self.repo.op_id().hex(), changes: ordered, skipped })
    }

    /// The visible commits of the change of `first` that are not among `copies`.
    fn outside(
        &self,
        first: &Commit,
        copies: &[Commit],
        revsets: &Revsets,
    ) -> Result<Vec<Outside>, VcsError> {
        let (offsets, left): (Vec<usize>, Vec<CommitId>) =
            visible_offsets(self.repo.as_ref(), first.change_id())?
                .into_iter()
                .filter(|(_, id)| copies.iter().all(|copy| copy.id() != id))
                .unzip();
        if left.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<String> = left.iter().map(CommitId::hex).collect();
        let expr = format!("({}) & immutable()", ids.join(" | "));
        let immutable = self.evaluate(self.repo.as_ref(), &expr, revsets)?;
        let commits = self.change_infos(self.repo.as_ref(), &left)?;
        Ok(left
            .iter()
            .zip(commits)
            .zip(offsets)
            .map(|((id, commit), offset)| Outside {
                change_id: first.change_id().reverse_hex(),
                commit,
                offset,
                reason: if immutable.iter().any(|held| held.id() == id) {
                    OutsideReason::Immutable
                } else {
                    OutsideReason::Revset
                },
            })
            .collect())
    }

    /// The history of `copies`, two or more commits of the change of `first`, and the values
    /// that jj finds in it.
    fn evolution(&self, first: &Commit, copies: &[Commit]) -> Result<Evolution, VcsError> {
        let graph = TruncatedEvolutionGraph::new(Arc::clone(&self.repo), copies.to_vec())
            .block_on()
            .map_err(backend(DOING))?;
        // With a tree given, jj merges no file for a value that nobody reads.
        let unread = TreeIdsAndLabels::new(first.tree());
        let result = converge_change(&graph, None, None, None, Some(unread))
            .block_on()
            .map_err(backend(DOING))?;
        let values = Values {
            parents: solved(result.parents),
            description: solved(result.description),
            author: solved(result.author),
        };
        Ok(Evolution { graph, values })
    }

    /// The report on `copies`, two or more commits of the change of `first`, read alone: its
    /// [`DivergentChange::over`] is empty.
    fn divergent_change(
        &self,
        first: &Commit,
        copies: &[Commit],
        outside: Vec<Outside>,
        evolution: &Evolution,
    ) -> Result<DivergentChange, VcsError> {
        let ids: Vec<CommitId> = copies.iter().map(|copy| copy.id().clone()).collect();
        let roots = remove_descendants(&self.repo, &ids).block_on().map_err(backend(DOING))?;
        let Values { parents, description, author: found } = &evolution.values;
        let offsets = visible_offsets(self.repo.as_ref(), first.change_id())?;
        let numbered = offsets.into_iter().filter_map(|(offset, id)| {
            copies.iter().find(|copy| *copy.id() == id).map(|copy| (offset, copy))
        });
        let mut change = DivergentChange {
            change_id: first.change_id().reverse_hex(),
            copies: numbered
                .map(|(offset, copy)| self.divergent_copy(copy, offset, roots.contains(copy.id())))
                .collect::<Result<_, _>>()?,
            outside,
            over: Vec::new(),
            found: Found {
                parents: parents
                    .as_ref()
                    .map(|parents| parents.iter().map(crate::commit_id).collect()),
                description: description.clone(),
                author: found.as_ref().map(author),
            },
            listing: String::new(),
        };
        change.listing = listing::token(&self.repo.op_id().hex(), &digest(&change));
        Ok(change)
    }

    fn divergent_copy(
        &self,
        copy: &Commit,
        offset: usize,
        parents_allowed: bool,
    ) -> Result<DivergentCopy, VcsError> {
        let view = self.repo.view();
        Ok(DivergentCopy {
            id: crate::commit_id(copy.id()),
            offset,
            change: self.change_info(copy)?,
            description: copy.description().to_owned(),
            time: crate::timestamp(&copy.committer().timestamp),
            author: author(copy.author()),
            parents: self.change_infos(self.repo.as_ref(), copy.parent_ids())?,
            working_copy: view.get_wc_commit_id(&self.workspace) == Some(copy.id()),
            bookmarks: view
                .local_bookmarks_for_commit(copy.id())
                .map(|(name, _)| name.as_str().to_owned())
                .collect(),
            conflicts: conflicted_paths(copy)?,
            conflict_label: copy.conflict_label(),
            parents_allowed,
        })
    }
}

/// The digest of the token of `change`: its ID, then its copies in order. Each other value is
/// a function of these and of the operation.
fn digest(change: &DivergentChange) -> String {
    let mut digest = Digest::default();
    digest.field(change.change_id.as_bytes());
    for copy in &change.copies {
        digest.field(copy.id.as_str().as_bytes());
    }
    digest.hex()
}

/// What a search for divergent changes evaluates.
struct Search {
    revset: String,
    revsets: Revsets,
    /// Only the change with this full ID.
    change: Option<String>,
}

/// How the copies of a change came to be, and the values that jj finds from that.
struct Evolution {
    graph: TruncatedEvolutionGraph,
    values: Values,
}

/// The values of a solution. None is a value that needs a choice.
struct Values {
    parents: Option<Vec<CommitId>>,
    description: Option<String>,
    author: Option<Signature>,
}

impl Values {
    fn needs(&self) -> Vec<ConvergeValue> {
        open_values(self.parents.is_none(), self.description.is_none(), self.author.is_none())
    }
}

/// The values that are open, in the order the user chooses them.
fn open_values(parents: bool, description: bool, author: bool) -> Vec<ConvergeValue> {
    [
        (parents, ConvergeValue::Parents),
        (description, ConvergeValue::Description),
        (author, ConvergeValue::Author),
    ]
    .into_iter()
    .filter_map(|(open, value)| open.then_some(value))
    .collect()
}

/// The solution of one change of a [`ConvergeAllRequest`], before the write.
struct Planned<'a> {
    change: DivergentChange,
    copies: &'a [Commit],
    parents: Vec<CommitId>,
    text: String,
    author: Signature,
    /// With the files of the user, unless the solution is over another one.
    tree: TreeIdsAndLabels,
    files: &'a [MergedFile<'a>],
}

impl Planned<'_> {
    fn change_id(&self) -> &ChangeId {
        #[expect(clippy::expect_used, reason = "invariant: a divergent change has copies")]
        self.copies.first().expect("a divergent change has copies").change_id()
    }

    /// Write the solution in place of the copies, and give its ID. The descendants of the
    /// copies stay as they are until [`Moves::rebase_descendants`]. `apply_solution` of jj-lib
    /// does the same, but it does not tell which commit each rebase gives.
    fn apply(&self, repo: &mut MutableRepo) -> Result<CommitId, VcsError> {
        let copies = || self.copies.iter().map(|copy| copy.id().clone());
        let tree = self.tree.to_merged_tree(repo.store());
        let solution = repo
            .new_commit(self.parents.clone(), tree)
            .set_change_id(self.change_id().clone())
            .set_description(self.text.clone())
            .set_author(self.author.clone())
            .set_predecessors(copies().collect())
            .write()
            .block_on()
            .map_err(backend(DOING))?;
        for copy in copies() {
            repo.set_rewritten_commit(copy, solution.id().clone());
        }
        Ok(solution.id().clone())
    }
}

/// The commit that replaced each commit of a transaction, by the ID of the old one.
#[derive(Default)]
struct Moves(HashMap<CommitId, CommitId>);

impl Moves {
    /// Rebase the descendants of the commits that `repo` rewrote, and keep where each went.
    fn rebase_descendants(&mut self, repo: &mut MutableRepo) -> Result<(), VcsError> {
        repo.rebase_descendants_with_options(
            &RevsetExpression::none(),
            &RebaseOptions::default(),
            |old, rebased| {
                let new = match rebased {
                    RebasedCommit::Rewritten(new) => new.id().clone(),
                    RebasedCommit::Abandoned { parent_id } => parent_id,
                };
                self.0.insert(old.id().clone(), new);
            },
        )
        .block_on()
        .map_err(backend("rebasing the descendants"))
    }

    /// The solution of `plan` as it is in `repo` now. `written` has the ID that each solution
    /// had first.
    fn solution(
        &self,
        repo: &MutableRepo,
        written: &HashMap<&ChangeId, CommitId>,
        plan: &Planned<'_>,
    ) -> Result<Commit, VcsError> {
        #[expect(clippy::expect_used, reason = "invariant: each plan is applied first")]
        let mut id = written.get(plan.change_id()).expect("each plan is applied first");
        while let Some(next) = self.0.get(id) {
            id = next;
        }
        repo.store().get_commit(id).map_err(backend("reading a commit"))
    }
}

/// Those of `conflicts`, the conflicted paths of `solution`, that one of its ancestors among
/// `lowest_first` holds with the same sides and bases, in any order.
fn inherited(
    repo: &MutableRepo,
    solution: &Commit,
    conflicts: &[Utf8PathBuf],
    lowest_first: &[&Commit],
) -> Result<Vec<InheritedConflict>, VcsError> {
    if conflicts.is_empty() {
        return Ok(Vec::new());
    }
    let mut below = Vec::new();
    for &other in lowest_first.iter().filter(|other| other.id() != solution.id()) {
        let index = repo.index();
        if index
            .is_ancestor(other.id(), solution.id())
            .block_on()
            .map_err(backend("reading the history"))?
        {
            below.push(other);
        }
    }
    let mut found = Vec::new();
    for path in conflicts {
        let own = value_at(solution, path)?;
        for &other in &below {
            if same_terms(&value_at(other, path)?, &own) {
                let from = other.change_id().reverse_hex();
                found.push(InheritedConflict { path: path.clone(), from });
                break;
            }
        }
    }
    Ok(found)
}

/// Whether `one` and `other` have the same sides and the same bases. The order of the parents
/// and of the copies sets the order of the terms, and a resolution does not depend on it.
fn same_terms(one: &MergedTreeValue, other: &MergedTreeValue) -> bool {
    fn same<'a, T: PartialEq + 'a>(
        mut one: impl Iterator<Item = &'a T>,
        other: impl Iterator<Item = &'a T>,
    ) -> bool {
        let mut left: Vec<&T> = other.collect();
        let found = one.all(|term| {
            left.iter().position(|&held| held == term).map(|at| left.swap_remove(at)).is_some()
        });
        found && left.is_empty()
    }
    same(one.adds(), other.adds()) && same(one.removes(), other.removes())
}

/// The place of the first of `changes` that no other one descends from. None when `changes` is
/// empty, or when each one has another over it.
fn topmost<'a>(changes: &(impl Iterator<Item = &'a DivergentChange> + Clone)) -> Option<usize> {
    changes
        .clone()
        .position(|one| changes.clone().all(|other| !other.over.contains(&one.change_id)))
}

/// The places of `planned`, each change before the changes that it descends from.
fn children_first(planned: &[Planned<'_>]) -> Result<Vec<usize>, VcsError> {
    let mut order = Vec::with_capacity(planned.len());
    let mut left: Vec<(usize, &Planned<'_>)> = planned.iter().enumerate().collect();
    while !left.is_empty() {
        let Some(top) = topmost(&left.iter().map(|(_, one)| &one.change)) else {
            let crossed = left.first().map(|(_, one)| one.change.change_id.clone());
            return Err(backend(DOING)(JjError::CrossedChanges(crossed.unwrap_or_default())));
        };
        order.push(left.remove(top).0);
    }
    Ok(order)
}

/// What the transaction of a converge gives back.
enum Step {
    /// The transaction writes nothing.
    Nothing(ConvergeOutcome),
    Solved(Box<(DivergentChange, Solution)>),
}

/// What an error of `jj_lib::converge` interrupts.
const DOING: &str = "converging a change";
/// What `jj_lib::converge` puts before the label of a copy.
const COPY_PREFIX: &str = "divergent commit: ";
/// The setting that names the commits `jj converge` searches.
const CONVERGE_SETTING: [&str; 2] = ["revsets", "converge"];

/// The copies of the one divergent change in `named`; none when no change has two commits.
fn one_divergent(named: &[Vec<Commit>]) -> Result<Option<&[Commit]>, VcsError> {
    let divergent: Vec<&[Commit]> =
        named.iter().map(Vec::as_slice).filter(|copies| copies.len() > 1).collect();
    match divergent.as_slice() {
        [] => Ok(None),
        [copies] => Ok(Some(copies)),
        several => {
            let changes = several.iter().filter_map(|copies| copies.first());
            Err(backend(DOING)(JjError::SeveralDivergent(
                changes.map(|copy| copy.change_id().reverse_hex()).collect(),
            )))
        }
    }
}

/// The copies in `graph` merged over `parents`.
fn solution_tree(
    graph: &TruncatedEvolutionGraph,
    parents: &[CommitId],
    author: &Signature,
) -> Result<TreeIdsAndLabels, VcsError> {
    // With the author and a description given, jj merges only the trees.
    let (author, description) = (Some(author.clone()), Some(String::new()));
    let result = converge_change(graph, author, description, Some(parents.to_vec()), None)
        .block_on()
        .map_err(backend(DOING))?;
    #[expect(clippy::expect_used, reason = "invariant: jj gives a tree when it has the parents")]
    Ok(result.tree.expect("jj gives a tree when it has the parents"))
}

/// `tree` with the text of each of `files` in place of what jj merged there.
fn with_files(
    store: &Arc<Store>,
    tree: TreeIdsAndLabels,
    files: &[MergedFile<'_>],
) -> Result<TreeIdsAndLabels, VcsError> {
    if files.is_empty() {
        return Ok(tree);
    }
    let tree = tree.to_merged_tree(store);
    let mut values: BTreeMap<RepoPathBuf, MergedTreeValue> = BTreeMap::new();
    for file in files {
        let path = RepoPathBuf::from_relative_path(file.path)
            .map_err(|_| VcsError::OutsideRepository(file.path.to_owned()))?;
        let value = match values.remove(&path) {
            Some(value) if !value.is_absent() => value,
            // An earlier fix that deletes the file leaves no value to read markers against.
            _ => tree.path_value(&path).block_on().map_err(backend("finding a path in a tree"))?,
        };
        let value = match value.as_resolved() {
            Some(Some(TreeValue::File { executable, copy_id, .. })) => {
                let id = store
                    .write_file(&path, &mut &*file.content)
                    .block_on()
                    .map_err(backend("writing a file"))?;
                let (executable, copy_id) = (*executable, copy_id.clone());
                Merge::normal(TreeValue::File { id, executable, copy_id })
            }
            Some(_) => return Err(backend(DOING)(JjError::NotInSolution(file.path.to_owned()))),
            None => parse_back(store, &path, &value, file.content, file.marker_length)?,
        };
        values.insert(path, value);
    }
    let mut builder = MergedTreeBuilder::new(tree);
    for (path, value) in values {
        builder.set_or_remove_merge(path, value).map_err(backend("writing a merged file"))?;
    }
    let tree = builder.write_tree().block_on().map_err(backend("writing a tree"))?;
    Ok(TreeIdsAndLabels::new(tree))
}

fn solved<T>(value: ConvergedAttribute<T>) -> Option<T> {
    match value {
        ConvergedAttribute::Solved(value) => Some(value),
        ConvergedAttribute::Unsolved { .. } => None,
    }
}

fn author(signature: &Signature) -> ConvergeAuthor {
    ConvergeAuthor {
        name: signature.name.clone(),
        email: signature.email.clone(),
        time: crate::timestamp(&signature.timestamp),
    }
}
