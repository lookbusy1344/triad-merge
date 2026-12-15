//! triad's `absorb` against `jj absorb` on hand-written histories (`DESIGN.md` §I5): renamed
//! files, executable bits, symlinks, conflicts already in the history and immutable commits,
//! from the corpus `script/gen-jj-cli-oracle` writes.

use std::collections::BTreeMap;

use serde::Deserialize;
use vcs::testing::Entry;
use vcs_jj::AbsorbRequest;
use vcs_jj::config::ConfigEnv;
use vcs_jj::testing::{Committed, Fixture, Stored, locked_jj_lib_version, without_conflict_labels};

const CORPUS: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/oracle/jj-cli-absorb-edges.json");
/// The name the corpus gives the working-copy commit.
const WORKING_COPY: &str = "@";
/// The name the corpus gives the root commit as a parent.
const ROOT: &str = "root";
const ROOT_ID: &str = "0000000000000000000000000000000000000000";

#[derive(Deserialize)]
struct Corpus {
    jj: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    id: String,
    /// Each commit in order: its parents' trees merged, `entries` written over them.
    commits: Vec<Step>,
    /// Tags, each with the commit it names.
    tags: BTreeMap<String, String>,
    /// The working-copy commit, built as a step.
    working_copy: Step,
    into: Option<String>,
    #[serde(default)]
    departure: Option<Departure>,
    after: After,
}

/// triad's departures from `jj absorb`.
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum Departure {
    /// jj refuses, or writes a conflict; triad keeps each hunk in the working copy, so the
    /// repository stays as it was (`DESIGN.md` §I4).
    AbsorbsNothing,
}

#[derive(Deserialize)]
struct Step {
    #[serde(default)]
    name: String,
    parents: Vec<String>,
    /// Each path's entry; none removes the path.
    entries: BTreeMap<String, Option<Kind>>,
}

/// What a tree holds at a path.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    File(String),
    Executable(String),
    Symlink(String),
    /// A conflict in jj's `snapshot` marker style, without labels.
    Conflict(String),
}

impl Kind {
    fn entry(&self) -> Entry<'_> {
        match self {
            Self::File(text) => Entry::File(text.as_bytes()),
            Self::Executable(text) => Entry::Executable(text.as_bytes()),
            Self::Symlink(target) => Entry::Symlink(target),
            Self::Conflict(_) => panic!("a step writes no conflict"),
        }
    }
}

impl From<Stored> for Kind {
    fn from(stored: Stored) -> Self {
        match stored {
            Stored::File(text) => Self::File(text),
            Stored::Executable(text) => Self::Executable(text),
            Stored::Symlink(target) => Self::Symlink(target),
            Stored::Conflict(text) => Self::Conflict(without_conflict_labels(&text)),
        }
    }
}

#[derive(Deserialize)]
struct After {
    refused: bool,
    commits: Commits,
}

/// Each visible commit by name, `@` for the working copy's.
type Commits = BTreeMap<String, CommitAfter>;

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
struct CommitAfter {
    parents: Vec<String>,
    entries: BTreeMap<String, Kind>,
}

fn corpus() -> Corpus {
    serde_json::from_str(&std::fs::read_to_string(CORPUS).expect("the corpus reads"))
        .expect("the corpus parses")
}

/// Commit `step` on the commits `made` names.
fn build(fixture: &Fixture, made: &BTreeMap<String, Committed>, step: &Step) -> Committed {
    let parents: Vec<&Committed> = step.parents.iter().map(|p| &made[p]).collect();
    let changes: Vec<(&str, Option<Entry>)> = step
        .entries
        .iter()
        .map(|(path, kind)| (path.as_str(), kind.as_ref().map(Kind::entry)))
        .collect();
    fixture.commit_over(&parents, &step.name, &changes)
}

/// Every visible commit of `fixture`, as the corpus records it.
fn visible(fixture: &Fixture) -> Commits {
    let visible = fixture.visible_commits();
    let mut names: BTreeMap<String, String> = visible
        .iter()
        .map(|v| {
            let name = if v.working_copy { WORKING_COPY.to_owned() } else { v.description.clone() };
            (v.commit.commit.clone(), name)
        })
        .collect();
    names.insert(ROOT_ID.to_owned(), ROOT.to_owned());
    let name = |id: &String| names.get(id).cloned().unwrap_or_else(|| format!("unknown {id}"));
    visible
        .iter()
        .map(|v| {
            let entries = fixture
                .tree_entries(&v.commit)
                .into_iter()
                .map(|(path, stored)| (path, Kind::from(stored)))
                .collect();
            (
                name(&v.commit.commit),
                CommitAfter { parents: v.parents.iter().map(name).collect(), entries },
            )
        })
        .collect()
}

/// Build `case` through jj-lib, absorb with triad, and give where it departs from jj.
fn departure(case: &Case) -> Option<String> {
    let fixture = Fixture::new();
    let mut made: BTreeMap<String, Committed> = BTreeMap::new();
    for step in &case.commits {
        let committed = build(&fixture, &made, step);
        made.insert(step.name.clone(), committed);
    }
    for (tag, commit) in &case.tags {
        fixture.set_tag(tag, &made[commit]);
    }
    let working_copy = build(&fixture, &made, &case.working_copy);
    fixture.edit(&working_copy);
    fixture.check_out_to_disk();
    let before = visible(&fixture);
    fixture
        .open()
        .with_config(ConfigEnv::default())
        .absorb(&AbsorbRequest {
            into: case.into.as_deref(),
            apply: true,
            ..AbsorbRequest::default()
        })
        .expect("triad absorbs");
    let triad = visible(&fixture);
    let expected = match case.departure {
        None => &case.after.commits,
        Some(Departure::AbsorbsNothing) => &before,
    };
    (triad != *expected)
        .then(|| format!("{}:\n  expected {expected:?}\n  triad    {triad:?}", case.id))
}

/// A case that writes a symlink. Windows checks out a symlink as a file without developer
/// mode, so those cases run on Unix alone.
fn has_symlink(case: &Case) -> bool {
    case.commits
        .iter()
        .chain([&case.working_copy])
        .flat_map(|step| step.entries.values().flatten())
        .any(|kind| matches!(kind, Kind::Symlink(_)))
}

/// The corpus runs in this many tests, each case in the one its index picks, so each test
/// stays inside nextest's limit on a loaded Windows runner.
const SHARDS: usize = 5;

fn shard(shard: usize) {
    let corpus = corpus();
    assert!(corpus.cases.len() >= SHARDS, "the corpus holds a case for each shard");
    let departures: Vec<String> = corpus
        .cases
        .iter()
        .skip(shard)
        .step_by(SHARDS)
        .filter(|case| cfg!(unix) || !has_symlink(case))
        .filter_map(departure)
        .collect();
    assert!(departures.is_empty(), "{}", departures.join("\n"));
}

#[test]
fn the_corpus_comes_from_the_jj_release_cargo_lock_pins() {
    assert_eq!(corpus().jj, locked_jj_lib_version(), "regenerate with script/gen-jj-cli-oracle");
}

#[test]
fn jj_refuses_only_the_cases_triad_departs_from() {
    for case in corpus().cases {
        if case.after.refused {
            assert!(matches!(case.departure, Some(Departure::AbsorbsNothing)), "{}", case.id);
        }
    }
}

macro_rules! shards {
    ($($name:ident = $shard:literal),* $(,)?) => {$(
        /// `absorb` leaves every commit as `jj absorb` does on this shard of the corpus,
        /// outside triad's marked departures.
        #[test]
        fn $name() {
            shard($shard);
        }
    )*};
}

shards!(
    absorb_edges_match_jj_0 = 0,
    absorb_edges_match_jj_1 = 1,
    absorb_edges_match_jj_2 = 2,
    absorb_edges_match_jj_3 = 3,
    absorb_edges_match_jj_4 = 4,
);
