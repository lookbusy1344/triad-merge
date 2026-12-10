//! `triad-merge edit` on the three directories jj checks out for a diff editor
//! (spec §6.1): the tree before a change, the tree after it, and a copy of the tree after it,
//! which the selection replaces.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

const BINARY: &str = env!("CARGO_BIN_EXE_triad-merge");
const ERROR_EXIT: i32 = 3;
const KEEP_LEFT: &str = r#"{"PickAll":{"scope":"All","sources":[{"Side":0}]}}"#;
const DROP_FIRST: &str = r#"{"Pick":{"region":1,"sources":[{"Side":0}]}}"#;
const DROP_FILE: &str = r#"{"PickFile":{"source":{"Side":0}}}"#;

/// A tree's files: each path and its bytes.
type Files<'a> = &'a [(&'a str, &'a str)];

struct Trees {
    dir: tempfile::TempDir,
}

impl Trees {
    /// `left` before the change, and `right` after it, which OUTPUT starts as a copy of.
    fn new(left: Files, right: Files) -> Self {
        let trees = Self { dir: tempfile::tempdir().expect("trees") };
        for (side, files) in [("left", left), ("right", right), ("output", right)] {
            fs::create_dir_all(trees.root(side)).expect("made");
            for (path, text) in files {
                trees.write(side, path, text);
            }
        }
        trees
    }

    fn root(&self, side: &str) -> PathBuf {
        self.dir.path().join("jj-diff-Ab12Cd").join(side)
    }

    fn file(&self, side: &str, path: &str) -> PathBuf {
        path.split('/').fold(self.root(side), |dir, name| dir.join(name))
    }

    fn write(&self, side: &str, path: &str, text: &str) {
        let path = self.file(side, path);
        fs::create_dir_all(path.parent().expect("a directory")).expect("made");
        fs::write(path, text).expect("written");
    }

    /// Run the edit with one command per pair of a path and its command.
    fn run(&self, commands: &[(&str, &str)]) -> Output {
        self.run_on(commands, ["left", "right", "output"].map(|side| self.root(side)))
    }

    fn run_on(&self, commands: &[(&str, &str)], paths: [PathBuf; 3]) -> Output {
        let lines: Vec<String> = commands
            .iter()
            .map(|(path, command)| format!("{{\"path\":\"{path}\",\"command\":{command}}}\n"))
            .collect();
        let file = self.dir.path().join("commands");
        fs::write(&file, lines.concat()).expect("commands");
        Command::new(BINARY)
            .env("TRIAD_LOG_DIR", self.dir.path().join("logs"))
            .env("TRIAD_CONFIG", self.dir.path().join("config.triad"))
            .env_remove("TRIAD_LOG")
            .current_dir(self.dir.path())
            .args(["edit", "--headless", "--commands"])
            .arg(file)
            .args(paths)
            .output()
            .expect("runs")
    }

    /// What OUTPUT holds after a run that exits with 0.
    fn selected(&self, commands: &[(&str, &str)]) -> BTreeMap<String, String> {
        let run = self.run(commands);
        assert_eq!(run.status.code(), Some(0), "{run:?}");
        assert_eq!((run.stdout.as_slice(), run.stderr.as_slice()), (&b""[..], &b""[..]));
        self.output()
    }

    /// OUTPUT's files. A link is not followed, and holds no text.
    fn output(&self) -> BTreeMap<String, String> {
        let root = self.root("output");
        let (mut found, mut pending) = (BTreeMap::new(), vec![root.clone()]);
        while let Some(dir) = pending.pop() {
            for entry in fs::read_dir(dir).expect("read") {
                let entry = entry.expect("an entry");
                let kind = entry.file_type().expect("a type");
                if kind.is_dir() {
                    pending.push(entry.path());
                } else if kind.is_file() {
                    let path = entry.path();
                    let below = path.strip_prefix(&root).expect("below the root");
                    let names: Vec<_> = below.iter().map(|n| n.to_str().expect("UTF-8")).collect();
                    found.insert(names.join("/"), fs::read_to_string(&path).expect("text"));
                }
            }
        }
        found
    }

    /// The message of a run that exits with 3 and leaves OUTPUT as it was.
    fn refused(&self, commands: &[(&str, &str)]) -> String {
        let before = self.output();
        let run = self.run(commands);
        assert_eq!(self.output(), before);
        message(&run)
    }
}

fn message(run: &Output) -> String {
    assert_eq!(run.status.code(), Some(ERROR_EXIT), "{run:?}");
    String::from_utf8(run.stderr.clone()).expect("UTF-8")
}

fn files(expected: Files) -> BTreeMap<String, String> {
    expected.iter().map(|(path, text)| ((*path).to_owned(), (*text).to_owned())).collect()
}

const BEFORE: Files = &[("gone.txt", "g\n"), ("same.txt", "s\n"), ("src/a.txt", "a\nb\nc\nd\ne\n")];
const AFTER: Files = &[("new/n.txt", "n\n"), ("same.txt", "s\n"), ("src/a.txt", "a\nB\nc\nD\ne\n")];

#[test]
fn without_a_command_every_change_stays() {
    assert_eq!(Trees::new(BEFORE, AFTER).selected(&[]), files(AFTER));
}

#[test]
fn each_path_takes_its_own_commands() {
    let commands = [("src/a.txt", DROP_FIRST), ("new/n.txt", KEEP_LEFT)];
    assert_eq!(
        Trees::new(BEFORE, AFTER).selected(&commands),
        files(&[("same.txt", "s\n"), ("src/a.txt", "a\nb\nc\nD\ne\n")])
    );
}

#[test]
fn dropping_every_change_gives_the_tree_before() {
    let commands = ["gone.txt", "new/n.txt", "src/a.txt"].map(|path| (path, KEEP_LEFT));
    assert_eq!(Trees::new(BEFORE, AFTER).selected(&commands), files(BEFORE));
}

/// A save after an earlier one, or after one that failed half way, gives the whole selection.
#[test]
fn a_selection_replaces_what_output_held() {
    let trees = Trees::new(BEFORE, AFTER);
    trees.write("output", "gone.txt", "stale\n");
    trees.write("output", "src/a.txt", "stale\n");
    fs::remove_dir_all(trees.file("output", "new")).expect("removed");
    assert_eq!(trees.selected(&[]), files(AFTER));
}

#[test]
fn a_file_that_became_a_directory_comes_back() {
    let (left, right): (Files, Files) = (&[("a", "file\n")], &[("a/b/c", "c\n"), ("a/d", "d\n")]);
    let all = ["a", "a/b/c", "a/d"].map(|path| (path, KEEP_LEFT));
    assert_eq!(Trees::new(left, right).selected(&all), files(left));
    assert_eq!(Trees::new(right, left).selected(&all), files(right));
}

#[test]
fn a_file_and_a_path_below_it_cannot_both_stay() {
    let (left, right): (Files, Files) = (&[("a", "file\n")], &[("a/b", "b\n"), ("z", "z\n")]);
    let commands = [("z", KEEP_LEFT), ("a", KEEP_LEFT)];
    assert_eq!(
        Trees::new(left, right).refused(&commands),
        "triad-merge: cannot keep both a and a/b: a would be a file and a directory\n"
    );
}

#[test]
fn a_command_for_a_path_without_a_change_writes_nothing() {
    for path in ["same.txt", "no.txt", "src"] {
        let trees = Trees::new(BEFORE, AFTER);
        let message = trees.refused(&[("new/n.txt", KEEP_LEFT), (path, KEEP_LEFT)]);
        let commands = trees.dir.path().join("commands");
        let start = format!("triad-merge: {}: line 2 ", commands.display());
        assert_eq!(message, format!("{start}names a path without a change: {path}\n"));
    }
}

#[test]
fn a_command_that_does_not_apply_writes_nothing() {
    let trees = Trees::new(BEFORE, AFTER);
    let message = trees.refused(&[("new/n.txt", KEEP_LEFT), ("src/a.txt", DROP_FILE)]);
    assert!(message.contains(": line 2 does not apply: "), "{message}");
    let message = trees.refused(&[("new/n.txt", KEEP_LEFT), ("src/a.txt", r#"{"Nothing":1}"#)]);
    assert!(message.contains(": line 2 is not a merge command: "), "{message}");
}

/// jj writes its instructions into the trees after the change, and removes them itself.
#[test]
fn jjs_instructions_are_no_change_unless_the_tree_before_holds_the_file() {
    const NAME: &str = "JJ-INSTRUCTIONS";
    let trees = Trees::new(BEFORE, AFTER);
    trees.write("right", NAME, "The content of this pane should NOT be edited. Any edits will be\nlost.\n\nYou are splitting\n");
    trees.write("output", NAME, "Please make your edits in this pane.\n\nYou are splitting\n");
    assert!(trees.refused(&[(NAME, KEEP_LEFT)]).contains("names a path without a change"));
    trees.write("left", NAME, "tracked\n");
    assert_eq!(trees.selected(&[(NAME, KEEP_LEFT)])[NAME], "tracked\n");
    let below = Trees::new(&[], &[("docs/JJ-INSTRUCTIONS", "mine\n")]);
    assert_eq!(below.selected(&[("docs/JJ-INSTRUCTIONS", KEEP_LEFT)]), files(&[]));
}

#[test]
fn trees_without_a_change_open_no_window() {
    let same: Files = &[("a.txt", "a\n")];
    let trees = Trees::new(same, same);
    let run = Command::new(BINARY)
        .env("TRIAD_LOG_DIR", trees.dir.path().join("logs"))
        .env("TRIAD_CONFIG", trees.dir.path().join("config.triad"))
        .current_dir(trees.dir.path())
        .arg("edit")
        .args(["left", "right", "output"].map(|side| trees.root(side)))
        .output()
        .expect("runs");
    assert_eq!(run.status.code(), Some(0), "{run:?}");
    assert_eq!(run.stderr, b"");
    assert_eq!(trees.output(), files(same));
}

#[test]
fn output_must_be_a_directory() {
    let trees = Trees::new(BEFORE, AFTER);
    let output = trees.dir.path().join("out");
    let paths = [trees.root("left"), trees.root("right"), output.clone()];
    let run = trees.run_on(&[], paths.clone());
    let start = format!("triad-merge: cannot read {}: ", output.display());
    assert!(message(&run).starts_with(&start), "{run:?}");
    fs::write(&output, "file\n").expect("written");
    let run = trees.run_on(&[], paths);
    let expected = format!("triad-merge: {} is not a directory\n", output.display());
    assert_eq!(message(&run), expected);
    assert_eq!(fs::read(&output).expect("stays"), b"file\n");
}

/// File by file, jj passes a submodule as a directory on each side: there is nothing to choose.
#[test]
fn a_directory_jj_passes_as_one_path_is_left_alone() {
    let trees = Trees::new(&[("sub/a", "a\n")], &[("sub/a", "b\n")]);
    let paths = ["left", "right", "output"].map(|side| trees.file(side, "sub"));
    fs::write(trees.file("output", "sub/a"), "untouched\n").expect("written");
    let run = trees.run_on(&[], paths);
    assert_eq!(run.status.code(), Some(0), "{run:?}");
    assert_eq!(trees.output(), files(&[("sub/a", "untouched\n")]));
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    const EXECUTABLE: u32 = 0o755;
    const READ_ONLY: u32 = 0o444;
    const EXECUTE_BITS: u32 = 0o111;

    fn set_mode(path: &std::path::Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("mode set");
    }

    /// A commit put a link in place of the directory `src`. Dropping both halves of the change
    /// gives the directory back, and the link's target stays as it was.
    #[test]
    fn a_directory_that_became_a_link_comes_back() {
        let trees = Trees::new(&[("src/a.txt", "before\n")], &[]);
        let outside = trees.dir.path().join("outside");
        fs::create_dir(&outside).expect("made");
        fs::write(outside.join("a.txt"), "mine\n").expect("written");
        for side in ["right", "output"] {
            symlink(&outside, trees.file(side, "src")).expect("linked");
        }
        let target = || fs::read_to_string(outside.join("a.txt")).expect("still there");
        assert_eq!(trees.selected(&[]), files(&[]));
        assert_eq!(fs::read_link(trees.file("output", "src")).expect("a link"), outside);
        assert_eq!(target(), "mine\n");
        let message = trees.refused(&[("src/a.txt", KEEP_LEFT)]);
        assert_eq!(
            message,
            "triad-merge: cannot keep both src and src/a.txt: src would be a file and a directory\n"
        );
        let both = [("src", DROP_FILE), ("src/a.txt", KEEP_LEFT)];
        assert_eq!(trees.selected(&both), files(&[("src/a.txt", "before\n")]));
        assert_eq!(target(), "mine\n");
        // The link again, over the directory the run before made.
        assert_eq!(trees.selected(&[]), files(&[]));
        assert_eq!(fs::read_link(trees.file("output", "src")).expect("a link"), outside);
    }

    /// A tree holds files, links and directories. A named pipe in one is refused unopened: a
    /// read would wait for a writer.
    #[test]
    fn a_named_pipe_in_a_tree_is_refused_and_nothing_written() {
        for side in ["left", "right"] {
            let trees = Trees::new(&[("a", "1\n"), ("f", "1\n")], &[("a", "2\n"), ("f", "2\n")]);
            let pipe = trees.file(side, "f");
            fs::remove_file(&pipe).expect("removed");
            assert!(Command::new("mkfifo").arg(&pipe).status().expect("runs").success());
            let message = trees.refused(&[("a", KEEP_LEFT)]);
            let expected =
                format!("triad-merge: cannot read {}: it is no regular file\n", pipe.display());
            assert_eq!(message, expected);
        }
    }

    /// Behind a link there is nothing of the tree's, whatever it is.
    #[test]
    fn a_named_pipe_behind_a_link_is_none_of_the_tree() {
        let trees = Trees::new(&[("src/f", "before\n")], &[]);
        let outside = trees.dir.path().join("outside");
        fs::create_dir(&outside).expect("made");
        let pipe = outside.join("f");
        assert!(Command::new("mkfifo").arg(&pipe).status().expect("runs").success());
        for side in ["right", "output"] {
            symlink(&outside, trees.file(side, "src")).expect("linked");
        }
        let both = [("src", DROP_FILE), ("src/f", KEEP_LEFT)];
        assert_eq!(trees.selected(&both), files(&[("src/f", "before\n")]));
    }

    #[test]
    fn a_slash_added_to_a_links_target_is_a_change() {
        let trees = Trees::new(&[], &[]);
        for (side, target) in [("left", "file"), ("right", "file/"), ("output", "file/")] {
            symlink(target, trees.file(side, "link")).expect("linked");
        }
        trees.selected(&[("link", DROP_FILE)]);
        let target = fs::read_link(trees.file("output", "link")).expect("a link");
        assert_eq!(target.as_os_str(), "file");
    }

    #[test]
    fn a_change_of_the_executable_bit_alone_is_a_change() {
        let trees = Trees::new(&[("run.sh", "x\n")], &[("run.sh", "x\n")]);
        set_mode(&trees.file("left", "run.sh"), READ_ONLY);
        for side in ["right", "output"] {
            set_mode(&trees.file(side, "run.sh"), EXECUTABLE);
        }
        let execute = || {
            let metadata = fs::metadata(trees.file("output", "run.sh")).expect("OUTPUT");
            metadata.permissions().mode() & EXECUTE_BITS
        };
        trees.selected(&[("run.sh", DROP_FILE)]);
        assert_eq!(execute(), 0);
        trees.selected(&[]);
        assert_eq!(execute(), EXECUTE_BITS);
    }
}
