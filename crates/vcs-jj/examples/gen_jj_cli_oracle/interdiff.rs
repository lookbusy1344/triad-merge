//! `jj-cli-interdiff.json`: seeded changes in two versions, `old` and `new`, with the patch
//! `jj interdiff --git` prints between them. Same-parent cases put both versions on `base`;
//! rebased cases put `new` on `other`, a sibling of `old` on `base`, so jj rebases `old` onto
//! `other` before it compares, and a rebase that conflicts shows as conflict markers. Versions
//! edit, add, delete and move files, and toggle final newlines. Both versions carry one
//! description, so the patch holds files alone.

use std::fs;
use std::path::Path;

use rand::{RngExt as _, SeedableRng as _};
use rand_chacha::ChaCha20Rng;
use serde::Serialize;

use crate::{FILES, Files, Generator, Jj, P_TOUCH, Tree, tree};

/// The seed of the same-parent cases' stream.
const SEED: u64 = 500_135_715_178;
/// The seed of the rebased cases' stream.
const REBASED_SEED: u64 = 500_135_715_179;
/// The inputs generated of each kind; the corpus keeps the first cases of each outcome.
const POOL: usize = 120;
const SAME_PARENT_CASES: usize = 24;
/// Rebased cases whose rebase of `old` merges cleanly, and those where it conflicts.
const REBASED_CLEAN_CASES: usize = 24;
const REBASED_CONFLICT_CASES: usize = 16;
/// A version's odds of moving a file to a free name, adding one and deleting one.
const P_MOVE: f64 = 0.2;
const P_ADD: f64 = 0.15;
const P_DELETE: f64 = 0.1;
const P_SECOND_FILE: f64 = 0.6;
/// The description both versions carry, and `base`'s and `other`'s.
const CHANGE: &str = "change";
const BASE: &str = "base";
const OTHER: &str = "other";
/// The start of a conflict in a patch line's text.
const CONFLICT_START: &str = "<<<<<<<";

#[derive(Serialize)]
struct Case {
    id: String,
    /// Each commit's whole tree: `base` on the root first.
    commits: Vec<Tree>,
    /// Each commit's parents, by index into `commits`; none for `base`.
    parents: Vec<Vec<usize>>,
    /// The two versions, by index into `commits`.
    old: usize,
    new: usize,
    /// `jj interdiff --from OLD --to NEW --git`.
    patch: String,
    /// The patch shows conflict markers: jj's rebase of `old` conflicts.
    conflicted: bool,
}

struct Input {
    commits: Vec<Files>,
    parents: Vec<Vec<usize>>,
    old: usize,
    new: usize,
}

impl Generator {
    /// Edit some of `files`, then maybe move, add or delete one, each change tagged `tag`.
    fn version(&mut self, files: &mut Files, tag: &str) {
        for file in files.values_mut() {
            if self.rng.random_bool(P_TOUCH) {
                self.edit(file, tag);
            }
        }
        let free = FILES.iter().copied().find(|path| !files.contains_key(path));
        if let Some(free) = free {
            if self.rng.random_bool(P_MOVE) {
                let from = *files.keys().next().expect("a version holds a file");
                let file = files.remove(from).expect("the file is there");
                files.insert(free, file);
            } else if self.rng.random_bool(P_ADD) {
                files.insert(free, self.file(tag));
            }
        }
        if files.len() > 1 && self.rng.random_bool(P_DELETE) {
            let last = *files.keys().last().expect("a version holds a file");
            files.remove(last);
        }
    }

    fn base(&mut self) -> Files {
        let mut files = Files::new();
        files.insert(FILES[0], self.file("base-"));
        if self.rng.random_bool(P_SECOND_FILE) {
            files.insert(FILES[1], self.file("base-"));
        }
        files
    }

    /// `base`, then `old` on it and `new`, `old` edited again, on it too.
    fn same_parent_case(&mut self) -> Input {
        let base = self.base();
        let mut old = base.clone();
        self.version(&mut old, "old-");
        let mut new = old.clone();
        self.version(&mut new, "new-");
        Input {
            commits: vec![base, old, new],
            parents: vec![vec![], vec![0], vec![0]],
            old: 1,
            new: 2,
        }
    }

    /// `base`, `other` and `old` on it, and `new` on `other`: `other`'s files where `old`
    /// left `base`'s, else `old`'s, edited again.
    fn rebased_case(&mut self) -> Input {
        let base = self.base();
        let mut other = base.clone();
        self.version(&mut other, "other-");
        let mut old = base.clone();
        self.version(&mut old, "old-");
        let mut new = other.clone();
        for (path, file) in &old {
            let untouched = base.get(path).is_some_and(|before| before.text() == file.text());
            if !untouched {
                new.insert(path, file.clone());
            }
        }
        for path in base.keys().filter(|path| !old.contains_key(*path)) {
            new.remove(path);
        }
        self.version(&mut new, "new-");
        Input {
            commits: vec![base, other, old, new],
            parents: vec![vec![], vec![0], vec![0], vec![1]],
            old: 2,
            new: 3,
        }
    }
}

fn description(input: &Input, index: usize) -> &'static str {
    match index {
        0 => BASE,
        _ if index == input.old || index == input.new => CHANGE,
        _ => OTHER,
    }
}

fn interdiff(dir: &Path, config: &Path, id: String, input: &Input) -> Case {
    fs::create_dir(dir).expect("the case's directory is made");
    let jj = Jj { dir, config };
    jj.run(&["git", "init"]);
    let mut changes: Vec<String> = Vec::with_capacity(input.commits.len());
    for (index, (files, parents)) in input.commits.iter().zip(&input.parents).enumerate() {
        // `jj git init` leaves an empty working copy on the root, which `base` takes.
        if !parents.is_empty() {
            let mut args = vec!["new"];
            args.extend(parents.iter().map(|&parent| changes[parent].as_str()));
            jj.run(&args);
        }
        jj.write(files);
        jj.run(&["describe", "-m", description(input, index)]);
        changes.push(jj.run(&["log", "--no-graph", "-r", "@", "-T", "change_id"]));
    }
    // triad shows a conflict as a diff side in `snapshot` style, whatever the user's style.
    let patch = jj.run(&[
        "interdiff",
        "--config",
        "ui.conflict-marker-style=\"snapshot\"",
        "--from",
        &changes[input.old],
        "--to",
        &changes[input.new],
        "--git",
    ]);
    let conflicted = patch
        .lines()
        .any(|line| line.get(1..).is_some_and(|text| text.starts_with(CONFLICT_START)));
    Case {
        id,
        commits: input.commits.iter().map(tree).collect(),
        parents: input.parents.clone(),
        old: input.old,
        new: input.new,
        patch,
        conflicted,
    }
}

fn run(root: &Path, config: &Path, kind: &str, inputs: &[Input]) -> Vec<Case> {
    inputs
        .iter()
        .enumerate()
        .map(|(index, input)| {
            let id = format!("{kind}-{index}");
            interdiff(&root.join(&id), config, id, input)
        })
        .filter(|case| !case.patch.is_empty())
        .collect()
}

fn pool(seed: u64, mut generate: impl FnMut(&mut Generator) -> Input) -> Vec<Input> {
    let mut generator = Generator { rng: ChaCha20Rng::seed_from_u64(seed), lines: 0 };
    (0..POOL).map(|_| generate(&mut generator)).collect()
}

/// The first `count` of `cases` whose rebase conflicts as `conflicted` says.
fn first(cases: Vec<Case>, conflicted: bool, count: usize) -> Vec<Case> {
    let kept: Vec<Case> =
        cases.into_iter().filter(|case| case.conflicted == conflicted).take(count).collect();
    assert_eq!(kept.len(), count, "the pool holds enough cases of each outcome");
    kept
}

/// The corpus as JSON, one case per line.
pub(crate) fn corpus(root: &Path, config: &Path, version: &str) -> String {
    let root = root.join("interdiff");
    fs::create_dir(&root).expect("the interdiff directory is made");
    let same = run(&root, config, "same", &pool(SEED, Generator::same_parent_case));
    let rebased = run(&root, config, "rebased", &pool(REBASED_SEED, Generator::rebased_case));
    let (clean, conflicts): (Vec<Case>, Vec<Case>) =
        rebased.into_iter().partition(|case| !case.conflicted);
    let cases: Vec<Case> = first(same, false, SAME_PARENT_CASES)
        .into_iter()
        .chain(first(clean, false, REBASED_CLEAN_CASES))
        .chain(first(conflicts, true, REBASED_CONFLICT_CASES))
        .collect();
    let lines: Vec<String> =
        cases.iter().map(|case| serde_json::to_string(case).expect("JSON")).collect();
    format!(
        "{{\"jj\":{},\"seed\":{SEED},\"rebased_seed\":{REBASED_SEED},\"cases\":[\n{}\n]}}\n",
        serde_json::to_string(version).expect("JSON"),
        lines.join(",\n")
    )
}
