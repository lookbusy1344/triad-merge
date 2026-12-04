//! `jj-cli-absorb-edges.json`: hand-written histories for `jj absorb` on what the seeded corpus
//! never draws: renamed files, executable bits, symlinks, conflicts already in the history, and
//! immutable commits. Each case builds its commits with jj's CLI, each one `jj new` on its
//! parents with entries written over their merged tree, then the working copy the same way, and
//! runs `jj absorb`. It records every visible commit after: its parents and each path's entry,
//! a conflict in jj's `snapshot` marker style without labels.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use vcs_jj::testing::without_conflict_labels;

use crate::Jj;

/// The working-copy commit's name.
const WORKING_COPY: &str = "@";
/// jj's root commit ID in a git store, and the name the corpus gives it.
const ROOT_ID: &str = "0000000000000000000000000000000000000000";
const ROOT: &str = "root";
/// Five lines, so edits two lines apart merge without a conflict.
const BASE: &str = "a1\na2\na3\na4\na5\n";
/// `BASE` with its fourth line replaced, as `c1` writes it.
const C1: &str = "a1\na2\na3\nc1\na5\n";
const B: &str = "b1\nb2\nb3\nb4\nb5\n";
/// The departure of a case where triad leaves the repository as it was: jj refuses, or
/// writes a conflict, and triad keeps each hunk in the working copy.
const ABSORBS_NOTHING: &str = "absorbs-nothing";

fn file(text: &str) -> Value {
    json!({ "file": text })
}

fn executable(text: &str) -> Value {
    json!({ "executable": text })
}

fn symlink(target: &str) -> Value {
    json!({ "symlink": target })
}

/// A commit named `name` on `parents`, with `entries` written over their merged tree; `null`
/// removes a path.
fn commit(name: &str, parents: &[&str], entries: &[(&str, Value)]) -> Value {
    let entries: BTreeMap<&str, Value> = entries.iter().cloned().collect();
    json!({ "name": name, "parents": parents, "entries": entries })
}

/// A case: `commits` in order, `tags` naming commits, the working copy on `wc_parents` with
/// `wc` written over them, and `--into` when given.
fn case(
    id: &str,
    commits: Vec<Value>,
    tags: &[(&str, &str)],
    (wc_parents, wc): (&[&str], &[(&str, Value)]),
    into: Option<&str>,
) -> Value {
    let tags: BTreeMap<&str, &str> = tags.iter().copied().collect();
    json!({
        "id": id,
        "commits": Value::Array(commits),
        "tags": tags,
        "working_copy": commit("", wc_parents, wc),
        "into": into,
    })
}

/// `spec` marked with a departure of triad's from jj, which the test applies to jj's result.
fn departing(mut spec: Value, departure: &str) -> Value {
    spec["departure"] = json!(departure);
    spec
}

/// `L` and `R` on `base` each replace `a.txt`'s third line, so their merge `M` conflicts
/// there; `M` also replaces `b.txt`'s fourth line.
fn conflicted() -> Vec<Value> {
    vec![
        commit("base", &[], &[("a.txt", file(BASE)), ("b.txt", file(B))]),
        commit("L", &["base"], &[("a.txt", file("a1\na2\nL\na4\na5\n"))]),
        commit("R", &["base"], &[("a.txt", file("a1\na2\nR\na4\na5\n"))]),
        commit("M", &["L", "R"], &[("b.txt", file("b1\nb2\nb3\nM\nb5\n"))]),
    ]
}

#[expect(clippy::too_many_lines, reason = "one literal per case, read in order")]
fn cases() -> Vec<Value> {
    let base = || commit("base", &[], &[("a.txt", file(BASE))]);
    let c1 = || commit("c1", &["base"], &[("a.txt", file(C1))]);
    let renamed = || commit("c1", &["base"], &[("a.txt", Value::Null), ("d.txt", file(BASE))]);
    vec![
        case(
            "an edit in a renamed file goes into the commit that renamed it",
            vec![base(), renamed()],
            &[],
            (&["c1"], &[("d.txt", file("a1\na2\nw\na4\na5\n"))]),
            None,
        ),
        case(
            "edits in a renamed file go into the rename and the edit after it",
            vec![
                base(),
                renamed(),
                commit("c2", &["c1"], &[("d.txt", file("a1\na2\na3\nc2\na5\n"))]),
            ],
            &[],
            (&["c2"], &[("d.txt", file("w1\na2\na3\nw4\na5\n"))]),
            None,
        ),
        departing(
            case(
                "a rename in the working copy deletes lines of two commits, which conflicts",
                vec![base(), c1()],
                &[],
                (&["c1"], &[("a.txt", Value::Null), ("d.txt", file(C1))]),
                None,
            ),
            ABSORBS_NOTHING,
        ),
        case(
            "a change of the executable bit alone stays",
            vec![base(), c1()],
            &[],
            (&["c1"], &[("a.txt", executable(C1))]),
            None,
        ),
        case(
            "an edit goes into its commit and the executable bit stays",
            vec![base(), c1()],
            &[],
            (&["c1"], &[("a.txt", executable("a1\na2\na3\nw\na5\n"))]),
            None,
        ),
        case(
            "edits to an executable file keep its bit in each commit",
            vec![
                commit("base", &[], &[("a.txt", executable(BASE))]),
                commit("c1", &["base"], &[("a.txt", executable(C1))]),
            ],
            &[],
            (&["c1"], &[("a.txt", executable("w1\na2\na3\nw4\na5\n"))]),
            None,
        ),
        case(
            "an edit goes into a commit before the one that set the executable bit",
            vec![base(), commit("c1", &["base"], &[("a.txt", executable(C1))])],
            &[],
            (&["c1"], &[("a.txt", executable("w1\na2\na3\nc1\na5\n"))]),
            None,
        ),
        case(
            "a symlink's new target stays and a file's edit goes",
            vec![commit("base", &[], &[("a.txt", file(BASE)), ("l", symlink("a.txt"))]), c1()],
            &[],
            (&["c1"], &[("a.txt", file("a1\na2\na3\nw\na5\n")), ("l", symlink("b.txt"))]),
            None,
        ),
        case(
            "a file the working copy turns into a symlink stays",
            vec![base(), c1()],
            &[],
            (&["c1"], &[("a.txt", symlink("b.txt"))]),
            None,
        ),
        case(
            "a file one commit added, turned into a symlink, stays",
            vec![base(), commit("c1", &["base"], &[("n.txt", file("n1\nn2\n"))])],
            &[],
            (&["c1"], &[("n.txt", symlink("a.txt"))]),
            None,
        ),
        case(
            "a symlink the working copy turns into a file stays",
            vec![commit("base", &[], &[("a.txt", file(BASE)), ("l", symlink("a.txt"))]), c1()],
            &[],
            (&["c1"], &[("l", file("text\n"))]),
            None,
        ),
        case(
            "edits go past a conflicted commit and its descendants rebase",
            {
                let mut commits = conflicted();
                commits.push(commit("D", &["M"], &[("a.txt", file("a1\na2\nboth\na4\nD\n"))]));
                commits
            },
            &[],
            (
                &["D"],
                &[
                    ("a.txt", file("w1\na2\nboth\na4\nw5\n")),
                    ("b.txt", file("w1\nb2\nb3\nM\nb5\n")),
                ],
            ),
            None,
        ),
        case(
            "an edit goes into a commit that holds a conflict in another file",
            conflicted(),
            &[],
            (&["M"], &[("b.txt", file("b1\nb2\nb3\nw\nb5\n"))]),
            None,
        ),
        case(
            "a file conflicted in the working copy's parent stays",
            conflicted(),
            &[],
            (
                &["M"],
                &[
                    ("a.txt", file("w1\na2\nboth\na4\na5\n")),
                    ("b.txt", file("w1\nb2\nb3\nM\nb5\n")),
                ],
            ),
            None,
        ),
        case(
            "an edit to lines an immutable commit wrote stays",
            vec![base(), c1()],
            &[("t", "base")],
            (&["c1"], &[("a.txt", file("w1\na2\na3\nw4\na5\n"))]),
            None,
        ),
        departing(
            case(
                "an --into that names only an immutable commit absorbs nothing",
                vec![base(), c1()],
                &[("t", "base")],
                (&["c1"], &[("a.txt", file("w1\na2\na3\nc1\na5\n"))]),
                Some("@--"),
            ),
            ABSORBS_NOTHING,
        ),
    ]
}

/// Remove whatever is at `path`, a file or a symlink.
fn remove(path: &Path) {
    if path.symlink_metadata().is_ok() {
        fs::remove_file(path).expect("a path is removed");
    }
}

#[cfg(unix)]
fn write_symlink(target: &str, path: &Path) {
    std::os::unix::fs::symlink(target, path).expect("a symlink is written");
}

#[cfg(not(unix))]
fn write_symlink(_: &str, _: &Path) {
    panic!("the absorb edge cases write symlinks: generate them on macOS or Linux");
}

#[cfg(unix)]
fn set_executable(path: &Path, executable: bool) {
    use std::os::unix::fs::PermissionsExt as _;
    const EXECUTABLE: u32 = 0o755;
    const PLAIN: u32 = 0o644;
    let mode = if executable { EXECUTABLE } else { PLAIN };
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("the mode is set");
}

#[cfg(not(unix))]
fn set_executable(_: &Path, _: bool) {
    panic!("the absorb edge cases set executable bits: generate them on macOS or Linux");
}

/// Write `entries` to the working copy on disk.
fn write_entries(dir: &Path, entries: &Value) {
    for (path, entry) in entries.as_object().expect("entries") {
        let target = dir.join(path);
        remove(&target);
        let Some(entry) = entry.as_object() else { continue };
        let (kind, value) = entry.iter().next().expect("an entry kind");
        let value = value.as_str().expect("a string");
        match kind.as_str() {
            "symlink" => write_symlink(value, &target),
            "file" | "executable" => {
                fs::write(&target, value).expect("a file is written");
                set_executable(&target, kind == "executable");
            }
            other => panic!("unknown entry kind {other}"),
        }
    }
}

fn strs(value: &Value) -> Vec<&str> {
    value.as_array().expect("an array").iter().map(|v| v.as_str().expect("a string")).collect()
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git").arg("-C").arg(dir).args(args).output().expect("git runs");
    assert!(output.status.success(), "git {args:?} failed");
    String::from_utf8(output.stdout).expect("git prints UTF-8")
}

/// Each path of commit `id` and its entry.
fn entries(jj: &Jj<'_>, dir: &Path, id: &str) -> BTreeMap<String, Value> {
    const LIST: &str = r#"path ++ "\t" ++ file_type ++ "\t" ++ executable ++ "\n""#;
    let snapshot = "ui.conflict-marker-style=\"snapshot\"";
    let show = |path: &str| {
        jj.run(&["file", "show", "--ignore-working-copy", "--config", snapshot, "-r", id, path])
    };
    jj.run(&["file", "list", "--ignore-working-copy", "-r", id, "-T", LIST])
        .lines()
        .map(|line| {
            let [path, kind, exec] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("a path, a type and a mode: {line}");
            };
            let entry = match (kind, exec) {
                ("file", "true") => executable(&show(path)),
                ("file", _) => file(&show(path)),
                ("symlink", _) => symlink(&git(dir, &["cat-file", "-p", &format!("{id}:{path}")])),
                ("conflict", _) => json!({ "conflict": without_conflict_labels(&show(path)) }),
                _ => panic!("an entry of type {kind} at {path}"),
            };
            (path.to_owned(), entry)
        })
        .collect()
}

/// Every visible commit by name, `@` for the working copy's: its parents and entries.
fn visible(jj: &Jj<'_>, dir: &Path) -> BTreeMap<String, Value> {
    const LOG: &str = r#"commit_id ++ "\t" ++ description.first_line() ++ "\t" ++ parents.map(|c| c.commit_id()).join(",") ++ "\t" ++ if(current_working_copy, "@", "-") ++ "\n""#;
    let listed =
        jj.run(&["log", "--ignore-working-copy", "--no-graph", "-r", "all() ~ root()", "-T", LOG]);
    let rows: Vec<Vec<&str>> = listed.lines().map(|line| line.split('\t').collect()).collect();
    let mut names: BTreeMap<&str, &str> = rows
        .iter()
        .map(|row| (row[0], if row[3] == WORKING_COPY { WORKING_COPY } else { row[1] }))
        .collect();
    names.insert(ROOT_ID, ROOT);
    let name =
        |id: &str| names.get(id).map_or_else(|| format!("unknown {id}"), |n| (*n).to_owned());
    rows.iter()
        .map(|row| {
            let parents: Vec<String> = row[2].split(',').map(&name).collect();
            (name(row[0]), json!({ "parents": parents, "entries": entries(jj, dir, row[0]) }))
        })
        .collect()
}

/// Build `spec` with jj's CLI in its own directory, run `jj absorb`, and give the spec with
/// the repository after.
fn run(scratch: &Path, index: usize, config: &Path, mut spec: Value) -> Value {
    let dir = scratch.join(format!("absorb-edge-{index}"));
    fs::create_dir(&dir).expect("the case's directory is made");
    let jj = Jj { dir: &dir, config };
    jj.run(&["git", "init"]);
    let mut changes: BTreeMap<String, String> = BTreeMap::new();
    let new_on = |step: &Value, changes: &BTreeMap<String, String>| {
        let parents: Vec<&str> =
            strs(&step["parents"]).iter().map(|p| changes[*p].as_str()).collect();
        let mut args = vec!["new"];
        args.extend(if parents.is_empty() { vec!["root()"] } else { parents });
        jj.run(&args);
        write_entries(&dir, &step["entries"]);
    };
    for step in spec["commits"].as_array().expect("commits") {
        new_on(step, &changes);
        let name = step["name"].as_str().expect("a name");
        jj.run(&["describe", "-m", name]);
        changes
            .insert(name.to_owned(), jj.run(&["log", "--no-graph", "-r", "@", "-T", "change_id"]));
    }
    for (tag, commit) in spec["tags"].as_object().expect("tags") {
        let change = &changes[commit.as_str().expect("a commit")];
        jj.run(&["tag", "set", tag, "-r", change]);
    }
    new_on(&spec["working_copy"], &changes);
    let mut args = vec!["absorb"];
    if let Some(into) = spec["into"].as_str() {
        args.extend(["--into", into]);
    }
    let refused = !jj.output(&args).status.success();
    spec["after"] = json!({ "refused": refused, "commits": visible(&jj, &dir) });
    spec
}

/// The corpus, as JSON with one case per line.
pub fn corpus(scratch: &Path, config: &Path, version: &str) -> String {
    let lines: Vec<String> = cases()
        .into_iter()
        .enumerate()
        .map(|(index, spec)| {
            serde_json::to_string(&run(scratch, index, config, spec)).expect("JSON")
        })
        .collect();
    format!(
        "{{\"jj\":{},\"cases\":[\n{}\n]}}\n",
        serde_json::to_string(version).expect("JSON"),
        lines.join(",\n")
    )
}
