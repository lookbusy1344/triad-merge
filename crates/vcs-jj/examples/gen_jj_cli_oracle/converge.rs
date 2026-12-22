//! `jj-cli-converge.json`: repositories with one divergent change, built step by step with
//! jj's CLI, then converged by `jj converge --no-interactive`. Each case records the copies
//! as jj lists them, oldest first, and the repository after, in the form of the resolve
//! corpus.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use crate::Jj;
use crate::resolve::{after, commit, operations, strs, write_files};

/// The change that each case makes divergent. Its original changes no file.
const CHANGE: &str = "X";
const G: &str = "a\nb\nc\nd\ne\n";

/// A copy of [`CHANGE`]: `files` go into it, it moves onto `parent`, and `description`
/// replaces its own.
fn copy(description: Option<&str>, parent: Option<&str>, files: &[(&str, &str)]) -> Value {
    json!({ "description": description, "parent": parent, "edit": commit("", &[], files)["files"] })
}

/// `G` with `text` as its line at `index`.
fn line(index: usize, text: &str) -> String {
    let mut lines: Vec<&str> = G.lines().collect();
    lines[index] = text;
    lines.join("\n") + "\n"
}

/// `base` writes `g`; `P` and `Q` on it write a file each; `X` is on `base`.
fn case(id: &str, layout: &str, copies: &[Value]) -> Value {
    json!({
        "id": id,
        "layout": layout,
        "fetched": false,
        "commits": [
            commit("base", &[], &[("g", G)]),
            commit("P", &["base"], &[("p", "p\n")]),
            commit("Q", &["base"], &[("q", "q\n")]),
            commit(CHANGE, &["base"], &[]),
        ],
        "build": copies,
        "stacked": false,
        "children": [],
        "bookmarks": {},
        "tags": {},
        "working_copy": commit("", &["base"], &[]),
    })
}

fn with(mut spec: Value, fields: &Value) -> Value {
    for (name, value) in fields.as_object().expect("fields") {
        spec[name] = value.clone();
    }
    spec
}

fn cases() -> Vec<Value> {
    let (first, last) = (line(0, "A"), line(4, "E"));
    let edits = [copy(None, None, &[("g", &first)]), copy(Some("two"), None, &[("g", &last)])];
    vec![
        case("two copies", "colocated", &edits),
        case(
            "three copies",
            "internal",
            &[
                copy(None, None, &[("g", &first)]),
                copy(None, None, &[("h", "h\n")]),
                copy(Some("three"), None, &[("g", &last)]),
            ],
        ),
        with(
            case("a copy is a descendant of another", "colocated", &edits),
            &json!({ "stacked": true }),
        ),
        case(
            "one copy moved to another parent",
            "colocated",
            &[copy(Some("two"), None, &[("g", &last)]), copy(None, Some("P"), &[])],
        ),
        case(
            "the copies moved to different parents",
            "colocated",
            &[copy(Some("two"), Some("Q"), &[]), copy(None, Some("P"), &[])],
        ),
        case(
            "the copies edit one line",
            "colocated",
            &[
                copy(None, None, &[("g", &line(2, "X"))]),
                copy(Some("two"), None, &[("g", &line(2, "Y"))]),
            ],
        ),
        with(
            case("bookmarks and @ on the copies", "colocated", &edits),
            &json!({
                "bookmarks": { "one": CHANGE, "two": "two" },
                "working_copy": { "edit": "two", "files": { "h": "h\n" } },
            }),
        ),
        with(
            case("descendants on two copies", "colocated", &edits),
            &json!({
                "children": [
                    commit("on X", &[CHANGE], &[("x", "x\n")]),
                    commit("on two", &["two"], &[("y", "y\n")]),
                ],
                "working_copy": commit("", &["on two"], &[]),
            }),
        ),
        with(
            case(
                "fetched copies",
                "colocated",
                &[copy(None, None, &[("g", &first)]), copy(None, None, &[("g", &last)])],
            ),
            &json!({ "fetched": true, "bookmarks": { "one": "#0", "two": "#1" } }),
        ),
        with(
            case("a tagged copy is immutable", "colocated", &edits),
            &json!({ "tags": { "t": "two" } }),
        ),
    ]
}

/// The commit IDs that `revset` names, oldest first.
fn ids(jj: &Jj<'_>, revset: &str) -> Vec<String> {
    let listed =
        jj.run(&["log", "--no-graph", "--reversed", "-r", revset, "-T", "commit_id ++ \"\\n\""]);
    listed.lines().map(ToOwned::to_owned).collect()
}

fn described(name: &str) -> String {
    format!("description(exact:{})", serde_json::to_string(&format!("{name}\n")).expect("JSON"))
}

/// The commit `name` names: its description, or `#N` for the copy at that place of `copies`.
fn id_of(jj: &Jj<'_>, copies: &[String], name: &str) -> String {
    if let Some(place) = name.strip_prefix('#') {
        return copies[place.parse::<usize>().expect("a place")].clone();
    }
    match <[String; 1]>::try_from(ids(jj, &described(name))) {
        Ok([id]) => id,
        Err(found) => panic!("{} commits described {name}", found.len()),
    }
}

/// A new commit for `step`, which becomes `@`.
fn make(jj: &Jj<'_>, dir: &Path, copies: &[String], step: &Value) {
    let parents: Vec<String> =
        strs(&step["parents"]).iter().map(|name| id_of(jj, copies, name)).collect();
    let mut args = vec!["new"];
    args.extend(parents.iter().map(String::as_str));
    if parents.is_empty() {
        args.push("root()");
    }
    jj.run(&args);
    write_files(dir, &step["files"]);
    let name = step["name"].as_str().expect("a name");
    if !name.is_empty() {
        jj.run(&["describe", "-m", name]);
    }
}

/// The jj commands that make `copy` from the commit `original`, its files from `edit`.
fn commands(
    copy: &Value,
    original: &str,
    edit: Option<&str>,
    parent: Option<&str>,
) -> Vec<Vec<String>> {
    let description = copy["description"].as_str().unwrap_or(CHANGE);
    let owned = |args: &[&str]| args.iter().map(|&arg| arg.to_owned()).collect::<Vec<_>>();
    let mut commands = Vec::new();
    if let Some(edit) = edit {
        commands.push(owned(&["squash", "--from", edit, "--into", original, "-m", description]));
    }
    if let Some(parent) = parent {
        commands.push(owned(&["rebase", "-r", original, "-d", parent]));
        if description != CHANGE {
            // The change ID follows the rebase.
            commands.push(owned(&["describe", &described(CHANGE), "-m", description]));
        }
    }
    commands
}

/// Make [`CHANGE`] divergent: each copy rewrites it from one operation. The copies' commit
/// IDs, as jj orders them.
fn diverge(jj: &Jj<'_>, dir: &Path, spec: &Value) -> Vec<String> {
    let original = id_of(jj, &[], CHANGE);
    let change = jj.run(&["log", "--no-graph", "-r", &original, "-T", "change_id"]);
    let copies = spec["build"].as_array().expect("copies");
    // The files of a copy come from a commit beside the original.
    let edits: Vec<Option<String>> = copies
        .iter()
        .enumerate()
        .map(|(index, copy)| {
            let files = &copy["edit"];
            (!files.as_object().expect("files").is_empty()).then(|| {
                let name = format!("edit {index}");
                make(jj, dir, &[], &json!({ "name": name, "parents": ["base"], "files": files }));
                id_of(jj, &[], &name)
            })
        })
        .collect();
    let parents: Vec<Option<String>> = copies
        .iter()
        .map(|copy| copy["parent"].as_str().map(|parent| id_of(jj, &[], parent)))
        .collect();
    jj.run(&["new", "root()"]);
    let operation = jj.run(&["op", "log", "--no-graph", "-n", "1", "-T", "id"]);
    for (index, copy) in copies.iter().enumerate() {
        let commands =
            commands(copy, &original, edits[index].as_deref(), parents[index].as_deref());
        // Only the first copy can take several commands: jj prints no ID of the operation
        // that a command at an earlier operation makes.
        assert!(index == 0 || commands.len() == 1, "one command makes a later copy");
        for command in &commands {
            let mut args: Vec<&str> = command.iter().map(String::as_str).collect();
            if index > 0 {
                args.extend(["--at-op", &operation]);
            }
            jj.run(&args);
        }
    }
    let made = ids(jj, &format!("change_id({change})"));
    assert_eq!(made.len(), copies.len(), "the change is divergent");
    made
}

/// `copies` as the test builds them again: description, parents by name and whole tree.
fn record(jj: &Jj<'_>, copies: &[String]) -> Value {
    copies
        .iter()
        .map(|id| {
            let line = |revset: &str| {
                let listed = jj.run(&[
                    "log",
                    "--no-graph",
                    "-r",
                    revset,
                    "-T",
                    "description.first_line() ++ \"\\n\"",
                ]);
                listed.lines().map(ToOwned::to_owned).collect::<Vec<_>>()
            };
            json!({ "name": line(id)[0], "parents": line(&format!("{id}-")), "files": jj.tree(id) })
        })
        .collect()
}

/// Build `spec` with jj's CLI, converge, and give the spec with the repository after.
fn run(scratch: &Path, index: usize, config: &Path, mut spec: Value) -> Value {
    let mut dir = scratch.join(format!("converge-{index}"));
    fs::create_dir(&dir).expect("the case's directory is made");
    let source = Jj { dir: &dir, config };
    let colocated = spec["layout"] == "colocated";
    source.run(if colocated { &["git", "init"] } else { &["git", "init", "--no-colocate"] });
    for step in spec["commits"].as_array().expect("commits") {
        make(&source, &dir, &[], step);
    }
    let mut copies = diverge(&source, &dir, &spec);
    spec["copies"] = record(&source, &copies);
    if spec["stacked"] == true {
        source.run(&["rebase", "-r", &copies[1], "-d", &copies[0]]);
        copies.clear();
    }
    let bookmarks = spec["bookmarks"].as_object().expect("bookmarks").clone();
    for (name, commit) in &bookmarks {
        let id = id_of(&source, &copies, commit.as_str().expect("a commit"));
        source.run(&["bookmark", "create", name, "-r", &id]);
    }
    if spec["fetched"] == true {
        let clone = scratch.join(format!("converge-{index}-clone"));
        let paths = [&dir, &clone].map(|path| path.to_str().expect("UTF-8").to_owned());
        source.run(&["git", "clone", &paths[0], &paths[1]]);
        dir = clone;
        for name in bookmarks.keys() {
            Jj { dir: &dir, config }.run(&["bookmark", "track", &format!("{name}@origin")]);
        }
    }
    let jj = Jj { dir: &dir, config };
    for step in spec["children"].as_array().expect("children") {
        make(&jj, &dir, &copies, step);
    }
    for (name, commit) in spec["tags"].as_object().expect("tags") {
        let id = id_of(&jj, &copies, commit.as_str().expect("a commit"));
        jj.run(&["tag", "set", name, "-r", &id]);
    }
    if let Some(edited) = spec["working_copy"]["edit"].as_str() {
        jj.run(&["edit", &id_of(&jj, &copies, edited)]);
        write_files(&dir, &spec["working_copy"]["files"]);
    } else {
        make(&jj, &dir, &copies, &spec["working_copy"]);
    }
    let before = operations(&jj);
    let refused = !jj.output(&["converge", "--no-interactive"]).status.success();
    let added = operations(&jj) - before;
    spec["after"] = after(&jj, &dir, colocated, refused, added);
    spec.as_object_mut().expect("a case").remove("build");
    spec
}

/// The corpus, as JSON with one case per line.
pub fn corpus(scratch: &Path, config: &Path, version: &str) -> String {
    let jj = Jj { dir: scratch, config };
    let revset = jj.run(&["config", "get", "revsets.converge"]);
    let lines: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = cases()
            .into_iter()
            .enumerate()
            .map(|(index, spec)| scope.spawn(move || run(scratch, index, config, spec)))
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                serde_json::to_string(&handle.join().expect("a case ends")).expect("JSON")
            })
            .collect()
    });
    format!(
        "{{\"jj\":{},\"default_revset\":{},\"cases\":[\n{}\n]}}\n",
        serde_json::to_string(version).expect("JSON"),
        serde_json::to_string(revset.trim_end()).expect("JSON"),
        lines.join(",\n")
    )
}
