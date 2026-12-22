//! triad against jj's own CLI (`DESIGN.md` §I1, §I4, §I9): the default revset aliases,
//! `absorb`, `resolve -r` and `converge`, from corpora `script/gen-jj-cli-oracle` writes with the jj release whose jj-lib
//! `Cargo.lock` pins.

use std::collections::BTreeMap;

use serde::Deserialize;
use vcs_jj::config::ConfigEnv;
use vcs_jj::testing::{Committed, Fixture, Held, locked_jj_lib_version, without_conflict_labels};
use vcs_jj::{AbsorbRequest, ConvergeMode, ConvergeOutcome, ConvergeRequest, DEFAULT_CONVERGE};

const ALIASES: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/oracle/jj-cli-aliases.json");
const ABSORB: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/oracle/jj-cli-absorb.json");
/// The name the corpus gives the working-copy commit among the conflicted.
const WORKING_COPY: &str = "@";

/// A file tree: each path and its text.
type Tree = BTreeMap<String, String>;

#[derive(Deserialize)]
struct Aliases {
    jj: String,
    aliases: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Corpus {
    jj: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    id: String,
    /// Commits on the root commit, `base` first; each commit's whole tree.
    commits: Vec<Tree>,
    /// Each commit's parents, by index into `commits`; none for `base`, on the root.
    parents: Vec<Vec<usize>>,
    working_copy: Tree,
    working_copy_parents: Vec<usize>,
    /// `--into`; none for jj's default.
    into: Option<String>,
    absorbed: Outcome,
}

/// What `jj absorb` left.
#[derive(Deserialize)]
struct Outcome {
    /// The commits it left conflicted: `base`, `c1`, … or `@`.
    conflicted: Vec<String>,
    /// Each commit's tree, in the order of [`Case::commits`]; none for a conflicted one.
    commits: Vec<Option<Tree>>,
    working_copy: Option<Tree>,
}

fn read<T: for<'de> Deserialize<'de>>(path: &str) -> T {
    serde_json::from_str(&std::fs::read_to_string(path).expect("the corpus reads"))
        .expect("the corpus parses")
}

/// A revset definition with each run of whitespace as one space.
fn normalised(defn: &str) -> String {
    defn.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_corpora_come_from_the_jj_release_cargo_lock_pins() {
    let version = locked_jj_lib_version();
    assert_eq!(read::<Aliases>(ALIASES).jj, version, "regenerate with script/gen-jj-cli-oracle");
    assert_eq!(read::<Corpus>(ABSORB).jj, version, "regenerate with script/gen-jj-cli-oracle");
    assert_eq!(
        read::<ResolveCorpus>(RESOLVE).jj,
        version,
        "regenerate with script/gen-jj-cli-oracle"
    );
    assert_eq!(
        read::<ConvergeCorpus>(CONVERGE).jj,
        version,
        "regenerate with script/gen-jj-cli-oracle"
    );
}

#[test]
fn the_default_aliases_are_jj_s() {
    let ours: BTreeMap<String, String> = vcs_jj::DEFAULT_ALIASES
        .iter()
        .map(|&(decl, defn)| (decl.to_owned(), normalised(defn)))
        .collect();
    let jj: BTreeMap<String, String> = read::<Aliases>(ALIASES)
        .aliases
        .into_iter()
        .map(|(decl, defn)| (decl, normalised(&defn)))
        .collect();
    assert_eq!(ours, jj);
}

/// Each path any tree of `case` holds.
fn paths(case: &Case) -> Vec<&str> {
    let mut paths: Vec<&str> = case
        .commits
        .iter()
        .chain([&case.working_copy])
        .chain(case.absorbed.commits.iter().flatten())
        .chain(&case.absorbed.working_copy)
        .flat_map(|tree| tree.keys().map(String::as_str))
        .collect();
    paths.sort_unstable();
    paths.dedup();
    paths
}

/// `tree` as the fixture reads it at each of `paths`.
fn expected(tree: &Tree, paths: &[&str]) -> Vec<Held> {
    paths
        .iter()
        .map(|path| tree.get(*path).map_or(Held::Absent, |text| Held::File(text.clone().into())))
        .collect()
}

fn held(fixture: &Fixture, commit: &Committed, paths: &[&str]) -> Vec<Held> {
    paths.iter().map(|path| fixture.held_in(commit, path)).collect()
}

/// Build `case`'s history on the root commit of `fixture` and its working copy, absorb with
/// triad, and give each commit's held paths after, then the working copy's. The cases of one
/// fixture share only the root: absorb reaches the ancestors of the working copy alone.
fn absorbed_by_triad(
    fixture: &Fixture,
    case: &Case,
    paths: &[&str],
) -> (Vec<Vec<Held>>, Vec<Held>) {
    let mut stack: Vec<Committed> = Vec::with_capacity(case.commits.len());
    for (index, (tree, parents)) in case.commits.iter().zip(&case.parents).enumerate() {
        let files: Vec<(&str, &[u8])> =
            tree.iter().map(|(path, text)| (path.as_str(), text.as_bytes())).collect();
        let parents: Vec<&Committed> = parents.iter().map(|&parent| &stack[parent]).collect();
        let committed = fixture.commit_on(&parents, &format!("c{index}"), &files);
        stack.push(committed);
    }
    let parents: Vec<&Committed> =
        case.working_copy_parents.iter().map(|&parent| &stack[parent]).collect();
    fixture.check_out(&parents);
    fixture.check_out_to_disk();
    for path in paths {
        let file = fixture.root().join(path);
        match case.working_copy.get(*path) {
            Some(text) => std::fs::write(&file, text).expect("a file is written"),
            None if file.exists() => std::fs::remove_file(&file).expect("a file is removed"),
            None => {}
        }
    }
    fixture
        .open()
        .with_config(ConfigEnv::default())
        .absorb(&AbsorbRequest {
            into: case.into.as_deref(),
            apply: true,
            ..AbsorbRequest::default()
        })
        .expect("triad absorbs");
    let commits =
        stack.iter().map(|commit| held(fixture, &fixture.latest(commit), paths)).collect();
    (commits, held(fixture, &fixture.working_copy_commit(), paths))
}

/// Where triad departs from `case`'s `jj absorb`, in `fixture`; none when it matches.
fn departure(fixture: &Fixture, case: &Case) -> Option<String> {
    let paths = paths(case);
    let (commits, working_copy) = absorbed_by_triad(fixture, case, &paths);
    let input = expected(&case.working_copy, &paths);
    if !case.absorbed.conflicted.is_empty() {
        // jj wrote a conflict; triad keeps each hunk that would conflict in the working
        // copy, so no commit conflicts and the working copy holds what it held.
        let conflicted =
            commits.iter().chain([&working_copy]).flatten().any(|h| *h == Held::Conflict);
        return (conflicted || working_copy != input).then(|| {
            format!(
                "{}: jj conflicted {:?}; triad left {commits:?} and @ {working_copy:?}",
                case.id, case.absorbed.conflicted
            )
        });
    }
    let jj_commits: Vec<Vec<Held>> = case
        .absorbed
        .commits
        .iter()
        .map(|tree| expected(tree.as_ref().expect("a commit jj left resolved"), &paths))
        .collect();
    let jj_working_copy =
        expected(case.absorbed.working_copy.as_ref().expect("jj left @ resolved"), &paths);
    (commits != jj_commits || working_copy != jj_working_copy).then(|| {
        format!(
            "{} over {paths:?}:\n  jj    {jj_commits:?} @ {jj_working_copy:?}\n  triad {commits:?} @ {working_copy:?}",
            case.id
        )
    })
}

/// The corpus runs in this many tests, each case in the one its index picks, so each test
/// stays well inside nextest's limit under the full suite's load: two cases each. A case costs
/// about 70 ms on Linux and up to 8 s on a loaded Windows runner, and threads gain nothing on
/// a loaded machine.
const SHARDS: usize = 52;

/// The cases of shard `shard` that depart from `jj absorb`.
fn absorb_shard(shard: usize) {
    let corpus = read::<Corpus>(ABSORB);
    assert!(corpus.cases.len() >= SHARDS, "the corpus holds a case for each shard");
    let cases: Vec<&Case> = corpus.cases.iter().skip(shard).step_by(SHARDS).collect();
    for case in &cases {
        assert_eq!(case.absorbed.commits.len(), case.commits.len(), "{}", case.id);
        assert_eq!(case.parents.len(), case.commits.len(), "{}", case.id);
        assert_eq!(
            case.absorbed.working_copy.is_none(),
            case.absorbed.conflicted.iter().any(|name| name == WORKING_COPY),
            "{}",
            case.id
        );
    }
    let fixture = Fixture::new();
    let departures: Vec<String> =
        cases.into_iter().filter_map(|case| departure(&fixture, case)).collect();
    assert!(
        departures.is_empty(),
        "{} cases of shard {shard} depart from jj absorb:\n{}",
        departures.len(),
        departures.join("\n")
    );
}

macro_rules! absorb_shards {
    ($($name:ident = $shard:literal),* $(,)?) => {$(
        /// `absorb` matches `jj absorb` on this shard of the corpus, except where jj writes
        /// a conflict.
        #[test]
        fn $name() {
            absorb_shard($shard);
        }
    )*};
}

absorb_shards!(
    absorb_matches_jj_0 = 0,
    absorb_matches_jj_1 = 1,
    absorb_matches_jj_2 = 2,
    absorb_matches_jj_3 = 3,
    absorb_matches_jj_4 = 4,
    absorb_matches_jj_5 = 5,
    absorb_matches_jj_6 = 6,
    absorb_matches_jj_7 = 7,
    absorb_matches_jj_8 = 8,
    absorb_matches_jj_9 = 9,
    absorb_matches_jj_10 = 10,
    absorb_matches_jj_11 = 11,
    absorb_matches_jj_12 = 12,
    absorb_matches_jj_13 = 13,
    absorb_matches_jj_14 = 14,
    absorb_matches_jj_15 = 15,
    absorb_matches_jj_16 = 16,
    absorb_matches_jj_17 = 17,
    absorb_matches_jj_18 = 18,
    absorb_matches_jj_19 = 19,
    absorb_matches_jj_20 = 20,
    absorb_matches_jj_21 = 21,
    absorb_matches_jj_22 = 22,
    absorb_matches_jj_23 = 23,
    absorb_matches_jj_24 = 24,
    absorb_matches_jj_25 = 25,
    absorb_matches_jj_26 = 26,
    absorb_matches_jj_27 = 27,
    absorb_matches_jj_28 = 28,
    absorb_matches_jj_29 = 29,
    absorb_matches_jj_30 = 30,
    absorb_matches_jj_31 = 31,
    absorb_matches_jj_32 = 32,
    absorb_matches_jj_33 = 33,
    absorb_matches_jj_34 = 34,
    absorb_matches_jj_35 = 35,
    absorb_matches_jj_36 = 36,
    absorb_matches_jj_37 = 37,
    absorb_matches_jj_38 = 38,
    absorb_matches_jj_39 = 39,
    absorb_matches_jj_40 = 40,
    absorb_matches_jj_41 = 41,
    absorb_matches_jj_42 = 42,
    absorb_matches_jj_43 = 43,
    absorb_matches_jj_44 = 44,
    absorb_matches_jj_45 = 45,
    absorb_matches_jj_46 = 46,
    absorb_matches_jj_47 = 47,
    absorb_matches_jj_48 = 48,
    absorb_matches_jj_49 = 49,
    absorb_matches_jj_50 = 50,
    absorb_matches_jj_51 = 51,
);

const RESOLVE: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/oracle/jj-cli-resolve.json");
/// The name the corpus gives the root commit as a parent.
const ROOT: &str = "root";

#[derive(Deserialize)]
struct ResolveCorpus {
    jj: String,
    cases: Vec<ResolveCase>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Layout {
    Colocated,
    Internal,
}

/// A repository built step by step, then one conflict written into a commit: by
/// `jj resolve -r` with a tool that writes a fixed result, and by triad's `resolve -r`.
#[derive(Deserialize)]
struct ResolveCase {
    id: String,
    layout: Layout,
    /// Each commit in order: its parents' trees merged, `files` written over them.
    commits: Vec<Step>,
    /// Bookmarks and tags, each with the commit it names.
    bookmarks: BTreeMap<String, String>,
    tags: BTreeMap<String, String>,
    /// A new working-copy commit on `parents`, with `files` written to disk and not yet
    /// snapshotted.
    working_copy: Step,
    resolve: Resolve,
    /// Where triad leaves the repository otherwise than jj, on purpose.
    #[serde(default)]
    departure: Option<Departure>,
    after: After,
}

/// triad's departures from `jj resolve -r`.
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum Departure {
    /// triad refuses an immutable commit before it snapshots the working copy, so the refusal
    /// writes no operation (`DESIGN.md` §I1); jj snapshots first.
    RefusedBeforeSnapshot,
    /// triad writes nothing for a result that reads back as the conflict the commit holds
    /// (spec §7.5.1); jj writes an operation.
    WritesNothing,
}

impl ResolveCase {
    /// jj's result as triad must leave the repository.
    fn expected(&self) -> After {
        let mut after = self.after.clone();
        match self.departure {
            None => {}
            Some(Departure::WritesNothing) => after.operations = 0,
            Some(Departure::RefusedBeforeSnapshot) => {
                after.operations = 0;
                // The working-copy commit keeps its parent's tree: nothing snapshotted.
                let [parent] = self.working_copy.parents.as_slice() else {
                    panic!("{}: one parent", self.id);
                };
                let tree = after.commits[parent].tree.clone();
                after.commits.get_mut(WORKING_COPY).expect("a working copy").tree = tree;
            }
        }
        after
    }
}

#[derive(Deserialize)]
struct Step {
    #[serde(default)]
    name: String,
    parents: Vec<String>,
    files: Tree,
}

#[derive(Deserialize)]
struct Resolve {
    /// A commit's name, or `@`.
    commit: String,
    path: String,
    result: String,
    marker_length: usize,
}

/// The repository after the write.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
struct After {
    refused: bool,
    /// The operations the write added, its snapshot included.
    operations: usize,
    /// Each visible commit by name, `@` for the working copy's.
    commits: BTreeMap<String, CommitAfter>,
    /// The working copy's files on disk, conflict markers without their labels.
    disk: Tree,
    /// The commit git's `HEAD` names; none in an internal repository.
    git_head: Option<String>,
    /// git's branches and tags, each with the commit it names.
    git_refs: Tree,
}

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
struct CommitAfter {
    parents: Vec<String>,
    /// Each path's text, a conflict materialised in jj's `snapshot` style without labels.
    tree: Tree,
}

/// The files under `dir`, `.jj` and `.git` aside, by path relative to `root`, conflict
/// markers without their labels.
fn disk(root: &camino::Utf8Path, dir: &camino::Utf8Path, files: &mut Tree) {
    for entry in dir.read_dir_utf8().expect("the directory reads") {
        let entry = entry.expect("an entry");
        let path = entry.path();
        if [".jj", ".git"].contains(&entry.file_name()) {
            continue;
        }
        if path.is_dir() {
            disk(root, path, files);
        } else {
            let relative = path.strip_prefix(root).expect("under the root");
            let text = std::fs::read_to_string(path).expect("a text file");
            files.insert(relative.as_str().replace('\\', "/"), without_conflict_labels(&text));
        }
    }
}

/// `fixture` as the corpus records a repository, `operations` the count the write added.
fn after(fixture: &Fixture, refused: bool, operations: usize) -> After {
    let visible = fixture.visible_commits();
    let mut names: BTreeMap<String, String> = visible
        .iter()
        .map(|v| {
            let name = if v.working_copy { WORKING_COPY.to_owned() } else { v.description.clone() };
            (v.commit.commit.clone(), name)
        })
        .collect();
    names.insert("0".repeat(40), ROOT.to_owned());
    let name = |id: &String| names.get(id).cloned().unwrap_or_else(|| format!("unknown {id}"));
    let commits = visible
        .iter()
        .map(|v| {
            let tree = fixture
                .tree_text(&v.commit)
                .into_iter()
                .map(|(path, text)| (path, without_conflict_labels(&text)))
                .collect();
            (
                name(&v.commit.commit),
                CommitAfter { parents: v.parents.iter().map(name).collect(), tree },
            )
        })
        .collect();
    let mut files = Tree::new();
    disk(fixture.root(), fixture.root(), &mut files);
    After {
        refused,
        operations,
        commits,
        disk: files,
        git_head: fixture.git_head().as_ref().map(name),
        git_refs: fixture.git_refs().into_iter().map(|(r, id)| (r, name(&id))).collect(),
    }
}

/// Build `case` through jj-lib, write its result with triad, and give the repository after.
fn resolved_by_triad(case: &ResolveCase) -> After {
    let fixture = match case.layout {
        Layout::Colocated => Fixture::colocated(),
        Layout::Internal => Fixture::internal(),
    };
    let mut made: BTreeMap<&str, Committed> = BTreeMap::new();
    for step in &case.commits {
        let files: Vec<(&str, &[u8])> =
            step.files.iter().map(|(path, text)| (path.as_str(), text.as_bytes())).collect();
        let parents: Vec<&Committed> = step.parents.iter().map(|p| &made[p.as_str()]).collect();
        let committed = if parents.is_empty() {
            fixture.commit_on(&[], &step.name, &files)
        } else {
            fixture.commit_merged(&parents, &step.name, &files)
        };
        made.insert(&step.name, committed);
    }
    for (bookmark, commit) in &case.bookmarks {
        fixture.set_bookmark(bookmark, &made[commit.as_str()]);
    }
    for (tag, commit) in &case.tags {
        fixture.set_tag(tag, &made[commit.as_str()]);
    }
    let parents: Vec<&Committed> =
        case.working_copy.parents.iter().map(|p| &made[p.as_str()]).collect();
    fixture.check_out(&parents);
    fixture.check_out_to_disk();
    for (path, text) in &case.working_copy.files {
        std::fs::write(fixture.root().join(path), text).expect("a file is written");
    }
    let target = if case.resolve.commit == WORKING_COPY {
        fixture.working_copy_commit()
    } else {
        made[case.resolve.commit.as_str()].clone()
    };
    let before = fixture.operation_count();
    let written = fixture.open().with_config(ConfigEnv::default()).write_conflict(
        &vcs::CommitId::new(target.commit),
        camino::Utf8Path::new(&case.resolve.path),
        case.resolve.result.as_bytes(),
        case.resolve.marker_length,
        false,
    );
    after(&fixture, written.is_err(), fixture.operation_count() - before)
}

/// The resolve corpus runs one case per test, as the absorb corpus shards ([`SHARDS`]): a case
/// takes up to 10 s on a loaded Windows runner.
const RESOLVE_SHARDS: usize = 9;

/// The cases of resolve shard `shard` that depart from `jj resolve -r`.
fn resolve_shard(shard: usize) {
    let corpus = read::<ResolveCorpus>(RESOLVE);
    assert!(corpus.cases.len() >= RESOLVE_SHARDS, "the corpus holds a case for each shard");
    let departures: Vec<String> = corpus
        .cases
        .iter()
        .skip(shard)
        .step_by(RESOLVE_SHARDS)
        .filter_map(|case| {
            let triad = resolved_by_triad(case);
            let expected = case.expected();
            (triad != expected)
                .then(|| format!("{}:\n  jj    {expected:?}\n  triad {triad:?}", case.id))
        })
        .collect();
    assert!(departures.is_empty(), "{}", departures.join("\n"));
}

macro_rules! resolve_shards {
    ($($name:ident = $shard:literal),* $(,)?) => {$(
        /// `resolve -r` leaves the repository as `jj resolve -r` does on this shard of the
        /// corpus, outside triad's marked departures.
        #[test]
        fn $name() {
            resolve_shard($shard);
        }
    )*};
}

resolve_shards!(
    resolve_matches_jj_0 = 0,
    resolve_matches_jj_1 = 1,
    resolve_matches_jj_2 = 2,
    resolve_matches_jj_3 = 3,
    resolve_matches_jj_4 = 4,
    resolve_matches_jj_5 = 5,
    resolve_matches_jj_6 = 6,
    resolve_matches_jj_7 = 7,
    resolve_matches_jj_8 = 8,
);

const CONVERGE: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/oracle/jj-cli-converge.json");
/// The change that each converge case makes divergent.
const CHANGE: &str = "X";
const CONVERGE_CASES: usize = 10;

#[derive(Deserialize)]
struct ConvergeCorpus {
    jj: String,
    /// jj's default of `revsets.converge`.
    default_revset: String,
    cases: Vec<ConvergeCase>,
}

/// A repository with one divergent change, built step by step, then converged by
/// `jj converge --no-interactive` and by triad.
#[derive(Deserialize)]
struct ConvergeCase {
    id: String,
    layout: Layout,
    /// The copies come from a clone, without predecessors, on the first commit.
    fetched: bool,
    /// Each commit in order, [`CHANGE`] the last: its parents' trees merged, `files` written
    /// over them.
    commits: Vec<Step>,
    /// The copies that replace [`CHANGE`], oldest first, `files` the whole tree.
    copies: Vec<Step>,
    /// The second copy then moves onto the first.
    stacked: bool,
    /// Commits made after the copies.
    children: Vec<Step>,
    /// A copy goes by its description, or by `#N`, its place in `copies`.
    bookmarks: BTreeMap<String, String>,
    tags: BTreeMap<String, String>,
    working_copy: WorkingCopy,
    after: After,
}

/// `@` as `jj edit` or `jj new` leaves it, with `files` written to disk and not yet
/// snapshotted.
#[derive(Deserialize)]
struct WorkingCopy {
    edit: Option<String>,
    #[serde(default)]
    parents: Vec<String>,
    files: Tree,
}

fn entries(files: &Tree) -> Vec<(&str, &[u8])> {
    files.iter().map(|(path, text)| (path.as_str(), text.as_bytes())).collect()
}

/// Commit `step` on its parents among `made`.
fn commit_step(fixture: &Fixture, made: &BTreeMap<String, Committed>, step: &Step) -> Committed {
    let parents: Vec<&Committed> = step.parents.iter().map(|p| &made[p]).collect();
    let files = entries(&step.files);
    if parents.is_empty() {
        fixture.commit_on(&[], &step.name, &files)
    } else {
        fixture.commit_merged(&parents, &step.name, &files)
    }
}

/// The copies of `case`, in its order, on the commits of `made`.
fn build_copies(
    fixture: &Fixture,
    made: &BTreeMap<String, Committed>,
    case: &ConvergeCase,
) -> Vec<Committed> {
    let files: Vec<Vec<(&str, &[u8])>> =
        case.copies.iter().map(|copy| entries(&copy.files)).collect();
    let parents: Vec<Vec<&Committed>> = case
        .copies
        .iter()
        .map(|copy| copy.parents.iter().map(|parent| &made[parent]).collect())
        .collect();
    let copies: Vec<_> = case
        .copies
        .iter()
        .zip(&parents)
        .zip(&files)
        .map(|((copy, parents), files)| (parents.as_slice(), copy.name.as_str(), files.as_slice()))
        .collect();
    let mut built = if case.fetched {
        fixture.fetch_copies(&copies)
    } else {
        fixture.diverge(&made[CHANGE], &copies)
    };
    if case.stacked {
        built[1] = fixture.rebase(&built[1], &built[0]);
    }
    built
}

/// Build `case` through jj-lib, converge with triad, and give the repository after.
fn converged_by_triad(case: &ConvergeCase) -> After {
    let fixture = match case.layout {
        Layout::Colocated => Fixture::colocated(),
        Layout::Internal => Fixture::internal(),
    };
    let mut made: BTreeMap<String, Committed> = BTreeMap::new();
    let steps = if case.fetched { &case.commits[..1] } else { &case.commits };
    for step in steps {
        made.insert(step.name.clone(), commit_step(&fixture, &made, step));
    }
    for (index, copy) in build_copies(&fixture, &made, case).into_iter().enumerate() {
        made.insert(format!("#{index}"), copy.clone());
        made.insert(case.copies[index].name.clone(), copy);
    }
    for step in &case.children {
        made.insert(step.name.clone(), commit_step(&fixture, &made, step));
    }
    for (bookmark, commit) in &case.bookmarks {
        fixture.set_bookmark(bookmark, &made[commit]);
    }
    for (tag, commit) in &case.tags {
        fixture.set_tag(tag, &made[commit]);
    }
    let WorkingCopy { edit, parents, files } = &case.working_copy;
    match edit {
        Some(edited) => fixture.edit(&made[edited]),
        None => fixture.check_out(&parents.iter().map(|p| &made[p]).collect::<Vec<_>>()),
    }
    fixture.check_out_to_disk();
    for (path, text) in files {
        fixture.write(path, text.as_bytes());
    }
    let before = fixture.operation_count();
    let request = ConvergeRequest { mode: ConvergeMode::Write, ..ConvergeRequest::default() };
    let refused = match fixture.open().with_config(ConfigEnv::default()).converge(&request) {
        Ok(ConvergeOutcome::Converged(_) | ConvergeOutcome::NoDivergence(_)) => false,
        Ok(ConvergeOutcome::NeedsChoice { .. }) => true,
        Err(error) => panic!("{}: {error:?}", case.id),
    };
    after(&fixture, refused, fixture.operation_count() - before)
}

#[test]
fn the_default_converge_revset_is_jj_s() {
    assert_eq!(DEFAULT_CONVERGE, read::<ConvergeCorpus>(CONVERGE).default_revset);
}

fn converge_case(index: usize) {
    let corpus = read::<ConvergeCorpus>(CONVERGE);
    assert_eq!(corpus.cases.len(), CONVERGE_CASES, "each case has a test");
    let case = &corpus.cases[index];
    assert_eq!(converged_by_triad(case), case.after, "{}", case.id);
}

macro_rules! converge_cases {
    ($($name:ident = $index:literal),* $(,)?) => {$(
        /// `converge` leaves the repository as `jj converge --no-interactive` does.
        #[test]
        fn $name() {
            converge_case($index);
        }
    )*};
}

converge_cases!(
    converge_matches_jj_0 = 0,
    converge_matches_jj_1 = 1,
    converge_matches_jj_2 = 2,
    converge_matches_jj_3 = 3,
    converge_matches_jj_4 = 4,
    converge_matches_jj_5 = 5,
    converge_matches_jj_6 = 6,
    converge_matches_jj_7 = 7,
    converge_matches_jj_8 = 8,
    converge_matches_jj_9 = 9,
);
