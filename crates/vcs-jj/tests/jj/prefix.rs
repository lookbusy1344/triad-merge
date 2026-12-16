//! The prefixes jj highlights: as short as names a commit among those `revsets.short-prefixes`
//! holds, and accepted as a revision at that length (spec §6.5).

use std::collections::HashMap;

use vcs::{ChangeInfo, FullIds, IdKind, Repository as _, VcsError};
use vcs_jj::JjRepository;
use vcs_jj::config::ConfigEnv;
use vcs_jj::testing::{Committed, Fixture};

/// A change ID is written in 16 letters and a commit ID in 16 digits, so two of this many
/// commits start alike in each.
const COMMITS: usize = 17;

struct History {
    fixture: Fixture,
    commits: Vec<Committed>,
    config: tempfile::TempDir,
}

impl History {
    /// Commits in a line, enough that one letter cannot tell them all apart.
    fn new() -> Self {
        let fixture = Fixture::new();
        let commits = (0..COMMITS)
            .map(|n| fixture.commit(&format!("c{n}"), &[("a.txt", format!("{n}\n").as_bytes())]))
            .collect();
        Self { fixture, commits, config: tempfile::tempdir().expect("a temporary directory") }
    }

    /// A commit whose ID, picked by `id`, starts as another's does.
    fn crowded(&self, id: FullId) -> &Committed {
        self.commits
            .iter()
            .find(|one| {
                let first = &id(one)[..1];
                self.commits.iter().filter(|other| id(other).starts_with(first)).count() > 1
            })
            .expect("two of 17 IDs start alike")
    }

    /// The repository read with `toml` as the user's whole config.
    fn open(&self, toml: &str) -> JjRepository {
        let path = self.config.path().join("config.toml");
        std::fs::write(&path, toml).expect("the config is written");
        let path = path.to_str().expect("UTF-8").to_owned();
        let environment = HashMap::from([("JJ_CONFIG".to_owned(), path)]);
        self.fixture.open().with_config(ConfigEnv { environment, ..ConfigEnv::default() })
    }
}

fn change_id(commit: &Committed) -> &str {
    &commit.change_id
}

fn commit_id(commit: &Committed) -> &str {
    &commit.commit
}

/// Reads one of a commit's two full IDs.
type FullId = fn(&Committed) -> &str;

const IDS: [(IdKind, FullId); 2] = [(IdKind::Change, change_id), (IdKind::Commit, commit_id)];

fn info(repo: &JjRepository, commit: &Committed) -> ChangeInfo {
    repo.describe(&vcs::CommitId::new(commit.commit.clone())).expect("the commit is read").change
}

fn unique(repo: &JjRepository, commit: &Committed, kind: IdKind) -> usize {
    info(repo, commit).unique(kind).expect("jj tells an ID's unique prefix")
}

/// The fewest characters of `commit`'s ID that start no other ID in the repository, the root
/// commit's and the working copy's among them.
fn unique_in_all(history: &History, commit: &Committed, id: FullId) -> usize {
    let own = id(commit);
    let visible = history.fixture.working_copy_commit();
    let others = history.commits.iter().chain([&visible]).map(id).filter(|other| *other != own);
    let shared = |other: &str| own.bytes().zip(other.bytes()).take_while(|(a, b)| a == b).count();
    others.map(shared).max().expect("other commits") + 1
}

#[test]
fn a_commit_keeps_both_ids_in_full_beside_the_short_ones() {
    let history = History::new();
    let repo = history.open("");
    for commit in &history.commits {
        let info = info(&repo, commit);
        let full =
            FullIds { commit: commit.commit.clone(), change: Some(commit.change_id.clone()) };
        assert_eq!(info.full, full);
        for (kind, id) in IDS {
            assert_eq!(info.full_id(kind), id(commit), "{kind:?}");
            assert!(
                id(commit).starts_with(info.id(kind)),
                "{kind:?}: the short ID starts the full one"
            );
        }
    }
}

#[test]
fn a_commit_in_the_scope_needs_fewer_characters_and_they_name_it() {
    let history = History::new();
    for (kind, id) in IDS {
        let commit = history.crowded(id);
        let repo = history.open(&format!("revsets.short-prefixes = \"{}\"", commit.commit));
        assert_eq!(unique(&repo, commit, kind), 1, "{kind:?}");
        let named = repo.commits(&id(commit)[..1]).expect("the prefix names the commit");
        assert_eq!(named, [vcs::CommitId::new(commit.commit.clone())], "{kind:?}");
    }
}

#[test]
fn without_a_scope_a_change_id_needs_enough_characters_for_the_whole_repository() {
    let history = History::new();
    let commit = history.crowded(change_id);
    let repo = history.open("revsets.short-prefixes = \"\"");
    let len = unique(&repo, commit, IdKind::Change);
    assert_eq!(len, unique_in_all(&history, commit, change_id));
    let named = repo.commits(&commit.change_id[..len]).expect("the prefix names the commit");
    assert_eq!(named, [vcs::CommitId::new(commit.commit.clone())]);
    match repo.commits(&commit.change_id[..len - 1]) {
        Err(VcsError::AmbiguousRevision(expr)) => assert_eq!(expr, commit.change_id[..len - 1]),
        other => panic!("expected an ambiguous revision, got {other:?}"),
    }
}

#[test]
fn the_log_revset_is_the_scope_when_short_prefixes_is_unset() {
    let history = History::new();
    let commit = history.crowded(change_id);
    let scoped = history.open(&format!("revsets.log = \"{}\"", commit.commit));
    assert_eq!(unique(&scoped, commit, IdKind::Change), 1);
    let both = format!("[revsets]\nlog = \"{}\"\nshort-prefixes = \"\"", commit.commit);
    let whole = unique_in_all(&history, commit, change_id);
    assert_eq!(unique(&history.open(&both), commit, IdKind::Change), whole);
}

#[test]
fn a_scope_that_names_a_missing_revision_leaves_the_whole_repository() {
    let history = History::new();
    let commit = history.crowded(change_id);
    let whole = unique_in_all(&history, commit, change_id);
    for scope in ["no-such-bookmark", "((", "no_such_function()"] {
        let repo = history.open(&format!("revsets.short-prefixes = \"{scope}\""));
        assert_eq!(unique(&repo, commit, IdKind::Change), whole, "{scope}");
        let named = repo.commits(&commit.change_id[..whole]).expect("the prefix names the commit");
        assert_eq!(named, [vcs::CommitId::new(commit.commit.clone())], "{scope}");
    }
}

#[test]
fn a_prefix_that_is_a_bookmark_s_name_grows_past_it() {
    let history = History::new();
    let commit = history.crowded(change_id);
    let other = history.commits.iter().find(|c| c.commit != commit.commit).expect("another");
    history.fixture.set_bookmark(&commit.change_id[..1], other);
    let repo = history.open(&format!("revsets.short-prefixes = \"{}\"", commit.commit));
    assert_eq!(unique(&repo, commit, IdKind::Change), 2);
}

#[test]
fn an_evolog_version_s_prefix_names_it() {
    let history = History::new();
    let last = history.commits.last().expect("a commit");
    history.fixture.amend(last, &[("a.txt", b"amended\n")]);
    history.fixture.check_out_to_disk();
    let mut repo = history.open("");
    let versions = repo.evolog(&last.change_id, None).expect("the versions are listed").versions;
    assert_eq!(versions.len(), 2);
    for version in versions {
        let full = version.commit.as_str();
        assert_eq!(version.short_commit(), &full[..8]);
        let named = repo.commits(&full[..version.unique]).expect("the prefix names the version");
        assert_eq!(named, std::slice::from_ref(&version.commit));
    }
}

#[test]
fn a_refresh_reads_the_scope_again() {
    let history = History::new();
    let mut repo = history.open("revsets.short-prefixes = \"@-\"");
    let last = history.commits.last().expect("a commit");
    assert_eq!(unique(&repo, last, IdKind::Change), 1);
    let first = &history.commits[0];
    history.fixture.check_out(&[first]);
    repo.refresh().expect("the repository is read again");
    assert_eq!(unique(&repo, first, IdKind::Change), 1);
    assert_eq!(unique(&repo, last, IdKind::Change), unique_in_all(&history, last, change_id));
}
