//! The divergent changes of a repository, and the commit that replaces the copies of one
//! (`converge`, spec §7.5.7, `DESIGN.md` §I9). `jj_lib::converge` decides each value.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use camino::Utf8PathBuf;
use jj_lib::backend::{ChangeId, CommitId, Signature};
use jj_lib::commit::Commit;
use jj_lib::config::ConfigGetResultExt as _;
use jj_lib::converge::{
    ConvergedAttribute, TreeIdsAndLabels, TruncatedEvolutionGraph, apply_solution, converge_change,
    remove_descendants,
};
use jj_lib::object_id::ObjectId as _;
use jj_lib::repo::{MutableRepo, Repo as _};
use merge_content::digest::Digest;
use pollster::FutureExt as _;
use vcs::{ChangeInfo, Timestamp, VcsError};

use crate::listing::{self, ListedAt};
use crate::native::{Mutated, conflicted_paths, revsets_from, visible_ids, visible_offsets};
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
    pub found: Found,
    /// The token that `--listed-at` takes: the first [`crate::SHORT_ID`] characters of the
    /// operation read, and a digest of the change and its copies.
    pub listing: String,
}

impl DivergentChange {
    /// The values that need a choice, in the order the user makes them.
    #[must_use]
    pub fn needs(&self) -> Vec<ConvergeValue> {
        let Found { parents, description, author } = &self.found;
        open_values(parents.is_none(), description.is_none(), author.is_none())
    }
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
    /// The commits that earlier writes of this run replaced ([`Converged::replaced`]).
    pub replaced: &'a [Replaced],
    pub mode: ConvergeMode<'a>,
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

/// A commit that a write hid, and the commit in its place. A revset that names the first by
/// its commit ID then names the second.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replaced {
    pub old: vcs::CommitId,
    pub new: vcs::CommitId,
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
    /// The copies and the descendants that the write replaced. Empty after a dry run.
    pub replaced: Vec<Replaced>,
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
        let search = Search {
            change: request.change.map(str::to_owned),
            ..self.search(request.revsets, request.replaced)?
        };
        let dry_run = request.mode == ConvergeMode::DryRun;
        let (rewrite, step) = self.rewrite_with(&search.revsets, dry_run, |this, repo| {
            this.converge_in(repo, request, &search)
        })?;
        Ok(match step {
            Step::Nothing(outcome) => outcome,
            Step::Solved(solved) => {
                let (change, solution) = *solved;
                let replaced = replaced(&change, &solution, &rewrite);
                let converged = Converged { change, solution, rewrite, replaced };
                ConvergeOutcome::Converged(Box::new(converged))
            }
        })
    }

    /// The commit whose full ID is `id`, visible or hidden.
    fn stored(&self, id: &str) -> Result<Commit, VcsError> {
        let id =
            CommitId::try_from_hex(id).ok_or_else(|| VcsError::UnknownRevision(id.to_owned()))?;
        self.repo.store().get_commit(&id).map_err(backend("reading a commit"))
    }

    /// Write the solution of the one change that `search` finds into `repo`.
    fn converge_in(
        &self,
        repo: &mut MutableRepo,
        request: &ConvergeRequest<'_>,
        search: &Search,
    ) -> Result<(Mutated, Step), VcsError> {
        if let ConvergeMode::WriteAt(previewed) = request.mode {
            self.check_at_operation(
                previewed,
                "checking the preview's operation",
                JjError::ChangedSincePreview,
            )?;
        }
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
        let target = self.working_copy_commit()?;
        let mutated = Mutated::new(target, None, Vec::new(), String::new());
        Ok((mutated, Step::Nothing(outcome)))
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
        self.divergences_after(revsets, &[])
    }

    /// [`JjRepository::divergences`] after writes that replaced the commits `replaced`. A
    /// commit ID in `revsets` that names a replaced commit names the one in its place.
    ///
    /// # Errors
    ///
    /// As [`JjRepository::divergences`].
    pub fn divergences_after(
        &mut self,
        revsets: &[String],
        replaced: &[Replaced],
    ) -> Result<Divergences, VcsError> {
        let search = self.search(revsets, replaced)?;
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
        let search = self.search(request.revsets, &[])?;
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
    fn search(&self, revsets: &[String], replaced: &[Replaced]) -> Result<Search, VcsError> {
        let env = self.config.clone().unwrap_or_else(config::ConfigEnv::from_process);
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
        let replaced = replaced
            .iter()
            .map(|one| (one.old.as_str().to_owned(), one.new.as_str().to_owned()))
            .collect();
        Ok(Search { revset, change: None, replaced, revsets: revsets_from(&settings)? })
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

    /// `commit`, or when it is hidden, the commit that the writes in `replaced` put in its
    /// place. After `jj undo`, a replaced commit is visible again and stays itself.
    fn in_place_of(
        &self,
        mut commit: Commit,
        replaced: &HashMap<String, String>,
    ) -> Result<Commit, VcsError> {
        // Each step uses an entry one time, so a cycle ends.
        for _ in 0..replaced.len() {
            let Some(new) = replaced.get(&commit.id().hex()) else { break };
            if visible_ids(self.repo.as_ref(), commit.change_id())?.contains(commit.id()) {
                break;
            }
            commit = self.stored(new)?;
        }
        Ok(commit)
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
            let commit = self.in_place_of(commit, &search.replaced)?;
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

    /// The report on `named`, the commits of each change that `search` finds.
    fn listed(&self, named: &[Vec<Commit>], search: &Search) -> Result<Divergences, VcsError> {
        let mut changes = Vec::new();
        let mut skipped = Vec::new();
        for copies in named {
            let Some(first) = copies.first() else { continue };
            let outside = self.outside(first, copies, &search.revsets)?;
            if copies.len() > 1 {
                let evolution = self.evolution(first, copies)?;
                changes.push(self.divergent_change(first, copies, outside, &evolution)?);
            } else {
                skipped.extend(outside);
            }
        }
        Ok(Divergences { operation: self.repo.op_id().hex(), changes, skipped })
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

    /// The report on `copies`, two or more commits of the change of `first`.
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

/// The commits of `change` and their descendants that `rewrite` replaced. None on a dry run.
fn replaced(change: &DivergentChange, solution: &Solution, rewrite: &Rewrite) -> Vec<Replaced> {
    if !rewrite.written {
        return Vec::new();
    }
    let copies = change
        .copies
        .iter()
        .map(|copy| Replaced { old: copy.id.clone(), new: solution.id.clone() });
    let descendants = rewrite.rewritten.iter().filter_map(|effect| {
        let old = vcs::CommitId::new(effect.change.full.commit.clone());
        effect.now.clone().map(|new| Replaced { old, new })
    });
    copies.chain(descendants).filter(|one| one.old != one.new).collect()
}

/// What a search for divergent changes evaluates.
struct Search {
    revset: String,
    revsets: Revsets,
    /// Only the change with this full ID.
    change: Option<String>,
    /// The commits that earlier writes replaced, as full IDs, old to new.
    replaced: HashMap<String, String>,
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

/// What the transaction of a converge gives back.
enum Step {
    /// The transaction writes nothing.
    Nothing(ConvergeOutcome),
    Solved(Box<(DivergentChange, Solution)>),
}

/// What an error of `jj_lib::converge` interrupts.
const DOING: &str = "converging a change";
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
