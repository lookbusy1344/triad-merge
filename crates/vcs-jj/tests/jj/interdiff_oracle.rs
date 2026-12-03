//! `interdiff` against `jj interdiff --git` (`DESIGN.md` §I5, §I6), from the corpus
//! `script/gen-jj-cli-oracle` writes with the jj release whose jj-lib `Cargo.lock` pins.
//!
//! jj's hunks may differ from any other diff of the same sides, so the check applies jj's
//! patch: for each file the patch names, it turns triad's old side into triad's new side.
//! Conflict markers compare without their labels, which name change and commit IDs.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use vcs_jj::InterdiffSide;
use vcs_jj::config::ConfigEnv;
use vcs_jj::testing::{Committed, Fixture, locked_jj_lib_version, without_conflict_labels};

const INTERDIFF: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/oracle/jj-cli-interdiff.json");
/// The corpus runs in this many tests, each case in the one its index picks.
const SHARDS: usize = 8;
/// The kinds of case the corpus holds, and how many: same-parent, rebased cleanly, rebased
/// into a conflict.
const SAME_PARENT_CASES: usize = 24;
const REBASED_CLEAN_CASES: usize = 24;
const REBASED_CONFLICT_CASES: usize = 16;

const FILE_HEADER: &str = "diff --git a/";
const NEW_FILE: &str = "new file mode ";
const DELETED_FILE: &str = "deleted file mode ";
const HUNK_HEADER: &str = "@@ -";
const NO_NEWLINE: &str = "\\ No newline at end of file";

/// A file tree: each path and its text.
type Tree = BTreeMap<String, String>;

#[derive(Deserialize)]
struct Corpus {
    jj: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    id: String,
    /// Each commit's whole tree: `base` on the root first.
    commits: Vec<Tree>,
    /// Each commit's parents, by index into `commits`; none for `base`.
    parents: Vec<Vec<usize>>,
    old: usize,
    new: usize,
    /// `jj interdiff --from OLD --to NEW --git`.
    patch: String,
    conflicted: bool,
}

fn corpus() -> Corpus {
    let text = std::fs::read_to_string(INTERDIFF).expect("the corpus reads");
    serde_json::from_str(&text).expect("the corpus parses")
}

/// One file of a git patch: its path, whether it is new or deleted, and its hunks.
#[derive(Debug, Default)]
struct FilePatch {
    path: String,
    added: bool,
    deleted: bool,
    hunks: Vec<Hunk>,
}

/// A hunk: where it starts in the old text, counted from 1, how many old lines it covers,
/// and its lines, each with its mark (` `, `-` or `+`) and its text with its line ending.
#[derive(Debug)]
struct Hunk {
    old_start: usize,
    old_count: usize,
    lines: Vec<(char, String)>,
}

/// The count of a hunk range, `start,count` or `start` for one line.
fn range(text: &str) -> (usize, usize) {
    let (start, count) = text.split_once(',').unwrap_or((text, "1"));
    (start.parse().expect("a line number"), count.parse().expect("a line count"))
}

fn parse(diff: &str) -> Vec<FilePatch> {
    let mut files: Vec<FilePatch> = Vec::new();
    for line in diff.split_inclusive('\n') {
        let text = line.strip_suffix('\n').unwrap_or(line);
        if let Some(rest) = text.strip_prefix(FILE_HEADER) {
            let (path, _) = rest.split_once(" b/").expect("a git file header");
            files.push(FilePatch { path: path.to_owned(), ..FilePatch::default() });
            continue;
        }
        let file = files.last_mut().expect("a line after a file header");
        if text.starts_with(NEW_FILE) {
            file.added = true;
        } else if text.starts_with(DELETED_FILE) {
            file.deleted = true;
        } else if let Some(rest) = text.strip_prefix(HUNK_HEADER) {
            let ranges = rest.split(" @@").next().expect("a hunk header");
            let (old, _) = ranges.split_once(" +").expect("both ranges");
            let (old_start, old_count) = range(old);
            file.hunks.push(Hunk { old_start, old_count, lines: Vec::new() });
        } else if text == NO_NEWLINE {
            let hunk = file.hunks.last_mut().expect("a hunk");
            let (_, last) = hunk.lines.last_mut().expect("a line before the marker");
            last.pop();
        } else if let Some(hunk) = file.hunks.last_mut() {
            let mark = text.chars().next().expect("a hunk line has its mark");
            hunk.lines.push((mark, without_conflict_labels(&format!("{}\n", &text[1..]))));
        }
    }
    files
}

/// `old` with `hunks` applied, each line it keeps or removes checked against `old`; an error
/// names the first line that does not match.
fn apply(old: &str, hunks: &[Hunk]) -> Result<String, String> {
    let lines: Vec<&str> = old.split_inclusive('\n').collect();
    let mut out = String::with_capacity(old.len());
    let mut at = 0;
    for hunk in hunks {
        // An empty old range names the line before it.
        let start = if hunk.old_count == 0 { hunk.old_start } else { hunk.old_start - 1 };
        out.extend(lines.get(at..start).ok_or("a hunk before the one above it")?.iter().copied());
        at = start;
        for (mark, text) in &hunk.lines {
            if *mark == '+' {
                out.push_str(text);
                continue;
            }
            match lines.get(at) {
                Some(line) if line == text => {}
                found => return Err(format!("line {}: patch {text:?}, side {found:?}", at + 1)),
            }
            at += 1;
            if *mark == ' ' {
                out.push_str(text);
            }
        }
    }
    out.extend(lines[at..].iter().copied());
    Ok(out)
}

/// A side's text with conflict labels removed; an absent file is empty.
fn text(side: &InterdiffSide) -> Result<String, String> {
    match side {
        InterdiffSide::Absent => Ok(String::new()),
        InterdiffSide::File(bytes) => {
            let text = std::str::from_utf8(bytes).map_err(|error| error.to_string())?;
            Ok(without_conflict_labels(text))
        }
        InterdiffSide::Other => Err("neither a file nor absent".to_owned()),
    }
}

/// Where triad's interdiff of `case` departs from jj's patch, built in `fixture`; none when
/// jj's patch names triad's paths and turns each old side into its new side.
fn departure(fixture: &Fixture, case: &Case) -> Option<String> {
    let mut commits: Vec<Committed> = Vec::with_capacity(case.commits.len());
    for (index, (tree, parents)) in case.commits.iter().zip(&case.parents).enumerate() {
        let files: Vec<(&str, &[u8])> =
            tree.iter().map(|(path, text)| (path.as_str(), text.as_bytes())).collect();
        let parents: Vec<&Committed> = parents.iter().map(|&parent| &commits[parent]).collect();
        commits.push(fixture.commit_on(&parents, &format!("{}-{index}", case.id), &files));
    }
    let mut repo = fixture.open().with_config(ConfigEnv::default());
    let interdiff = repo
        .interdiff(&commits[case.old].commit, &commits[case.new].commit)
        .expect("the interdiff");
    let ours: BTreeSet<String> = repo
        .interdiff_paths(&interdiff)
        .expect("the changed paths")
        .into_iter()
        .map(String::from)
        .collect();
    let files = parse(&case.patch);
    let theirs: BTreeSet<String> = files.iter().map(|file| file.path.clone()).collect();
    if ours != theirs {
        return Some(format!("{}: jj names {theirs:?}, triad {ours:?}", case.id));
    }
    let problems: Vec<String> = files
        .iter()
        .filter_map(|file| {
            let [old, new] =
                repo.interdiff_sides(&interdiff, file.path.as_str().into()).expect("the two sides");
            let shape = (old == InterdiffSide::Absent, new == InterdiffSide::Absent);
            if shape != (file.added, file.deleted) {
                return Some(format!(
                    "{}: absent {shape:?}, jj's patch {:?}",
                    file.path,
                    (file.added, file.deleted)
                ));
            }
            let applied = text(&old).and_then(|old| apply(&old, &file.hunks));
            match (applied, text(&new)) {
                (Ok(applied), Ok(new)) if applied == new => None,
                (applied, new) => Some(format!(
                    "{}: jj's patch gives {applied:?}, triad's new side {new:?}",
                    file.path
                )),
            }
        })
        .collect();
    (!problems.is_empty()).then(|| format!("{}:\n  {}", case.id, problems.join("\n  ")))
}

#[test]
fn the_interdiff_corpus_comes_from_the_jj_release_cargo_lock_pins() {
    let corpus = corpus();
    assert_eq!(corpus.jj, locked_jj_lib_version(), "regenerate with script/gen-jj-cli-oracle");
    let rebased =
        corpus.cases.iter().filter(|case| case.parents[case.new] != case.parents[case.old]);
    let conflicted = rebased.clone().filter(|case| case.conflicted).count();
    assert_eq!(
        (corpus.cases.len(), rebased.count(), conflicted),
        (
            SAME_PARENT_CASES + REBASED_CLEAN_CASES + REBASED_CONFLICT_CASES,
            REBASED_CLEAN_CASES + REBASED_CONFLICT_CASES,
            REBASED_CONFLICT_CASES
        )
    );
}

/// The cases of shard `shard` that depart from `jj interdiff`.
fn interdiff_shard(shard: usize) {
    let corpus = corpus();
    let fixture = Fixture::new();
    let departures: Vec<String> = corpus
        .cases
        .iter()
        .skip(shard)
        .step_by(SHARDS)
        .filter_map(|case| departure(&fixture, case))
        .collect();
    assert!(
        departures.is_empty(),
        "{} cases of shard {shard} depart from jj interdiff:\n{}",
        departures.len(),
        departures.join("\n")
    );
}

macro_rules! interdiff_shards {
    ($($name:ident = $shard:literal),* $(,)?) => {$(
        /// `interdiff` lists the paths `jj interdiff --git` names, and jj's patch turns each
        /// old side into triad's new side, on this shard of the corpus.
        #[test]
        fn $name() {
            interdiff_shard($shard);
        }
    )*};
}

interdiff_shards!(
    interdiff_matches_jj_0 = 0,
    interdiff_matches_jj_1 = 1,
    interdiff_matches_jj_2 = 2,
    interdiff_matches_jj_3 = 3,
    interdiff_matches_jj_4 = 4,
    interdiff_matches_jj_5 = 5,
    interdiff_matches_jj_6 = 6,
    interdiff_matches_jj_7 = 7,
);
