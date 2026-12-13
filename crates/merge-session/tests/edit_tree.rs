//! The trees a diff editor chooses between, as its window reads and writes them (spec §6.1).

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use merge_content::ByteLimit;
use merge_core::merge3::{LEFT, RIGHT};
use merge_session::edit::Chosen;
use merge_session::edit_tree::{Change, Entry, Tree, TreeError};
use merge_session::invocation::Edit;
use tempfile::TempDir;

/// What jj 0.48 writes into OUTPUT for `jj split` when it passes three directories.
const NOTE: &str = "Please make your edits in this pane.\n\nYou are using the experimental 3-pane \
    diff editor config. Some of\nthe following instructions may have been written with a \
    2-pane\ndiff editing in mind and be a little inaccurate.\n\nYou are splitting a commit into \
    two: tqvkutmr 77a54e66 two things\n\nThe diff initially shows the changes in the commit \
    you're splitting.\n";

struct Trees(TempDir);

impl Trees {
    /// The tree before a change, the tree after it, and OUTPUT, a copy of the tree after it.
    fn new(left: &[(&str, &str)], right: &[(&str, &str)]) -> Self {
        let trees = Self(tempfile::tempdir().expect("trees"));
        for (side, files) in [("left", left), ("right", right), ("output", right)] {
            fs::create_dir_all(trees.root(side)).expect("made");
            for (name, text) in files {
                fs::write(trees.root(side).join(name), text).expect("written");
            }
        }
        trees
    }

    fn root(&self, side: &str) -> PathBuf {
        self.0.path().join(side)
    }

    fn read(&self) -> Tree {
        let [left, right, output] = ["left", "right", "output"].map(|side| self.root(side));
        Tree::read(Edit { left, right, output, title: None }, ByteLimit::default()).expect("reads")
    }

    fn output(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.root("output").join(name)).ok()
    }
}

#[test]
fn an_entry_says_what_the_change_does_to_its_path() {
    let trees = Trees::new(&[("a", "1\n"), ("c", "1\n")], &[("b", "2\n"), ("c", "2\n")]);
    let tree = trees.read();
    let found: Vec<_> = tree.entries().iter().map(|e| (e.path(), e.change(), e.whole())).collect();
    assert_eq!(
        found,
        [
            (Path::new("a"), Change::Deleted, false),
            (Path::new("b"), Change::Added, false),
            (Path::new("c"), Change::Modified, false),
        ]
    );
}

#[test]
fn a_dropped_path_is_as_before_the_change_and_the_rest_as_after_it() {
    let trees = Trees::new(
        &[("a", "1\n"), ("c", "1\n"), ("d", "1\n")],
        &[("b", "2\n"), ("c", "2\n"), ("d", "2\n")],
    );
    let dropped = [(0, LEFT), (1, LEFT), (2, LEFT), (3, RIGHT)];
    let chosen: BTreeMap<usize, Chosen> =
        dropped.into_iter().map(|(ix, side)| (ix, Chosen::Side(side))).collect();
    trees.read().write(&chosen).expect("writes");
    let held = ["a", "b", "c", "d"].map(|name| trees.output(name));
    assert_eq!(held, [Some("1\n"), None, Some("1\n"), Some("2\n")].map(|t| t.map(str::to_owned)));
}

#[test]
fn a_dropped_file_and_a_path_below_it_cannot_both_stay() {
    let trees = Trees::new(&[("a", "1\n")], &[]);
    for side in ["right", "output"] {
        fs::create_dir(trees.root(side).join("a")).expect("made");
        fs::write(trees.root(side).join("a").join("b"), "2\n").expect("written");
    }
    let error = trees.read().write(&BTreeMap::from([(0, Chosen::Side(LEFT))])).expect_err("both");
    assert!(
        matches!(&error, TreeError::Overlap { file, below } if file == "a" && below == "a/b"),
        "{error}"
    );
}

/// Another program filled the directory that replaced a file. The refused save removes none of
/// it, its empty directories included.
#[test]
fn a_directory_in_use_where_a_file_comes_back_stays_whole() {
    let trees = Trees::new(&[("a", "1\n")], &[]);
    let dir = trees.root("output").join("a");
    let empty = ["b", "d"].map(|name| dir.join(name));
    for made in &empty {
        fs::create_dir_all(made).expect("made");
    }
    fs::write(dir.join("c"), "mine\n").expect("written");
    let error = trees.read().write(&BTreeMap::from([(0, Chosen::Side(LEFT))])).expect_err("used");
    let TreeError::Write(error) = &error else { panic!("{error}") };
    assert_eq!((&error.path, error.source.kind()), (&dir, ErrorKind::DirectoryNotEmpty));
    assert!(empty.iter().all(|made| made.is_dir()));
    assert_eq!(trees.output("a/c").as_deref(), Some("mine\n"));
}

/// Empty directories are no part of a tree, so a file takes their place.
#[test]
fn a_file_comes_back_over_empty_directories() {
    let trees = Trees::new(&[("a", "1\n")], &[]);
    fs::create_dir_all(trees.root("output").join("a").join("b")).expect("made");
    trees.read().write(&BTreeMap::from([(0, Chosen::Side(LEFT))])).expect("writes");
    assert_eq!(trees.output("a").as_deref(), Some("1\n"));
}

#[test]
fn jjs_note_is_told_without_what_it_says_of_panes() {
    let trees = Trees::new(&[("a", "1\n")], &[("a", "2\n")]);
    assert_eq!(trees.read().instructions(), None);
    fs::write(trees.root("output").join("JJ-INSTRUCTIONS"), NOTE).expect("written");
    assert_eq!(
        trees.read().instructions(),
        Some(
            "You are splitting a commit into two: tqvkutmr 77a54e66 two things\n\nThe diff \
             initially shows the changes in the commit you're splitting."
        )
    );
}

#[test]
fn a_file_of_the_repository_is_no_note() {
    let trees = Trees::new(&[("JJ-INSTRUCTIONS", "mine\n")], &[("JJ-INSTRUCTIONS", "ours\n")]);
    assert_eq!(trees.read().instructions(), None);
}

/// jj leaves its note out when the change adds a file of that name, so both trees after it
/// hold the file.
#[test]
fn a_file_a_change_adds_by_the_notes_name_is_an_entry() {
    let trees = Trees::new(&[], &[("JJ-INSTRUCTIONS", "mine\n")]);
    let tree = trees.read();
    let found: Vec<_> = tree.entries().iter().map(|e| (e.path(), e.change())).collect();
    assert_eq!(found, [(Path::new("JJ-INSTRUCTIONS"), Change::Added)]);
    assert_eq!(tree.instructions(), None);
    tree.write(&BTreeMap::from([(0, Chosen::Side(LEFT))])).expect("writes");
    assert_eq!(trees.output("JJ-INSTRUCTIONS"), None);
}

#[test]
fn an_added_file_can_start_like_jjs_note() {
    let trees = Trees::new(
        &[],
        &[("JJ-INSTRUCTIONS", "You are splitting a commit into two: an example.\n")],
    );
    let tree = trees.read();
    assert_eq!(
        tree.entries().iter().map(Entry::path).collect::<Vec<_>>(),
        [Path::new("JJ-INSTRUCTIONS")]
    );
    assert_eq!(tree.instructions(), None);
    tree.write(&BTreeMap::from([(0, Chosen::Side(LEFT))])).expect("writes");
    assert_eq!(trees.output("JJ-INSTRUCTIONS"), None);
}

/// The first lines of jj 0.48's notes for `split`, `commit`, `squash`, `restore`, `diffedit` and
/// `absorb`, with `-i` where the command takes it.
#[test]
fn jjs_command_note_is_used_when_right_is_output() {
    for note in [
        "You are splitting a commit into two: tqvkutmr 77a54e66 two things\n",
        "You are splitting the working-copy commit: tqvkutmr 77a54e66 two things\n",
        "You are moving changes from: tqvkutmr 77a54e66 two things\n",
        "You are restoring changes from: tqvkutmr 77a54e66 two things\n",
        "You are editing changes in: tqvkutmr 77a54e66 two things\n",
        "You are selecting changes from: tqvkutmr 77a54e66 two things to be considered for\n",
    ] {
        let trees = Trees::new(&[], &[("JJ-INSTRUCTIONS", note), ("a", "1\n")]);
        let right = trees.root("right");
        let roots = Edit { left: trees.root("left"), output: right.clone(), right, title: None };
        let tree = Tree::read(roots, ByteLimit::default()).expect("reads");
        assert_eq!(tree.entries().iter().map(Entry::path).collect::<Vec<_>>(), [Path::new("a")]);
        assert_eq!(tree.instructions(), Some(note.trim_end()));
    }
}

/// When RIGHT is OUTPUT, a save that drops a change replaces RIGHT's only copy. A later save
/// that keeps the change writes it back.
fn keeps_right_after_a_save_that_dropped_it(output: impl FnOnce(&Trees) -> PathBuf) {
    const BEFORE: &[u8] = b"\0before";
    const AFTER: &[u8] = b"\0after";
    let trees = Trees::new(&[("t", "1\n")], &[("t", "2\n")]);
    for side in ["left", "right"] {
        let bytes = if side == "left" { BEFORE } else { AFTER };
        fs::write(trees.root(side).join("b"), bytes).expect("written");
    }
    let roots = Edit {
        left: trees.root("left"),
        right: trees.root("right"),
        output: output(&trees),
        title: None,
    };
    let tree = Tree::read(roots, ByteLimit::default()).expect("reads");
    let paths: Vec<_> = tree.entries().iter().map(|e| (e.path(), e.whole())).collect();
    assert_eq!(paths, [(Path::new("b"), true), (Path::new("t"), false)]);
    let all = |side| BTreeMap::from([(0, Chosen::Side(side)), (1, Chosen::Side(side))]);
    let held = || ["b", "t"].map(|name| fs::read(trees.root("right").join(name)).expect("read"));
    tree.write(&all(LEFT)).expect("drops");
    assert_eq!(held(), [BEFORE, b"1\n"]);
    tree.write(&all(RIGHT)).expect("keeps");
    assert_eq!(held(), [AFTER, b"2\n"]);
}

#[test]
fn a_change_dropped_from_right_as_output_is_kept_again() {
    keeps_right_after_a_save_that_dropped_it(|trees| trees.root("right"));
}

/// OUTPUT names RIGHT by another path.
#[cfg(unix)]
#[test]
fn a_change_dropped_from_right_through_a_link_is_kept_again() {
    keeps_right_after_a_save_that_dropped_it(|trees| {
        let link = trees.0.path().join("link");
        std::os::unix::fs::symlink(trees.root("right"), &link).expect("linked");
        link
    });
}

/// A file dropped whole from the list and saved still opens on its change, when RIGHT is
/// OUTPUT: its lines stay to pick.
#[test]
fn a_file_dropped_and_saved_into_right_as_output_opens_on_its_change() {
    let trees = Trees::new(&[("t", "1\n")], &[("t", "2\n")]);
    let right = trees.root("right");
    let roots = Edit { left: trees.root("left"), output: right.clone(), right, title: None };
    let tree = Tree::read(roots, ByteLimit::default()).expect("reads");
    tree.write(&BTreeMap::from([(0, Chosen::Side(LEFT))])).expect("drops");
    assert_eq!(fs::read_to_string(trees.root("right").join("t")).expect("read"), "1\n");
    let document = tree.document(0, ByteLimit::default()).expect("opens");
    let sides: Vec<&str> =
        document.inputs().sides().iter().map(merge_core::text::Text::content).collect();
    assert_eq!(sides, ["1\n", "2\n"]);
}

/// A deletion dropped and saved into RIGHT as OUTPUT still opens as a deletion.
fn opens_a_dropped_deletion(path: &Path, output: impl FnOnce(&Trees) -> PathBuf) {
    let trees = Trees::new(&[], &[]);
    let left = trees.root("left");
    let file = left.join(path);
    fs::create_dir_all(file.parent().expect("parent")).expect("made");
    fs::write(file, "1\n").expect("written");
    let roots = Edit { left, right: trees.root("right"), output: output(&trees), title: None };
    let tree = Tree::read(roots, ByteLimit::default()).expect("reads");
    tree.write(&BTreeMap::from([(0, Chosen::Side(LEFT))])).expect("drops");
    assert_eq!(fs::read_to_string(trees.root("right").join(path)).expect("read"), "1\n");
    let document = tree.document(0, ByteLimit::default()).expect("opens");
    let sides: Vec<&str> =
        document.inputs().sides().iter().map(merge_core::text::Text::content).collect();
    assert_eq!(sides, ["1\n", ""]);
}

#[test]
fn a_deletion_dropped_and_saved_into_right_as_output_opens_as_a_deletion() {
    opens_a_dropped_deletion(Path::new("t"), |trees| trees.root("right"));
}

#[cfg(unix)]
#[test]
fn a_deletion_dropped_and_saved_into_right_through_a_link_opens_as_a_deletion() {
    opens_a_dropped_deletion(Path::new("t"), |trees| {
        let link = trees.0.path().join("link");
        std::os::unix::fs::symlink(trees.root("right"), &link).expect("linked");
        link
    });
}

#[cfg(unix)]
#[test]
fn a_deletion_below_missing_directories_opens_as_a_deletion_through_a_link() {
    let path = Path::new("dir").join("nested").join("t");
    opens_a_dropped_deletion(&path, |trees| {
        let link = trees.0.path().join("link");
        std::os::unix::fs::symlink(trees.root("right"), &link).expect("linked");
        link
    });
}

/// A read would wait for a writer.
#[cfg(unix)]
#[test]
fn a_file_replaced_by_a_named_pipe_after_the_listing_is_refused_unread() {
    let trees = Trees::new(&[("t", "1\n")], &[("t", "2\n")]);
    let tree = trees.read();
    let pipe = trees.root("left").join("t");
    fs::remove_file(&pipe).expect("removed");
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().expect("runs").success());
    let Err(error) = tree.document(0, ByteLimit::default()) else { panic!("refused") };
    assert_eq!(error.to_string(), format!("cannot read {}: it is no regular file", pipe.display()));
}

/// Its bytes could not be kept for a later save that keeps the change again.
#[test]
fn a_file_of_right_as_output_past_the_limit_is_refused() {
    const MIB: usize = 1 << 20;
    let trees = Trees::new(&[("b", "1\n")], &[]);
    let big = trees.root("right").join("b");
    fs::write(&big, vec![b'x'; MIB + 1]).expect("written");
    let right = trees.root("right");
    let roots = Edit { left: trees.root("left"), output: right.clone(), right, title: None };
    let limit = ByteLimit::from_mib(1).expect("a limit");
    let Err(error) = Tree::read(roots, limit) else { panic!("refused") };
    assert_eq!(
        error.to_string(),
        format!(
            "cannot read {}: the file holds 1048577 bytes or more, past the 1 MiB limit \
             (max-file-size-mib)",
            big.display()
        )
    );
}

/// jj 0.48 writes a note into RIGHT too when it passes three directories, and not the same one.
#[test]
fn jjs_notes_in_both_trees_are_no_entry() {
    const RIGHT_NOTE: &str = "The content of this pane should NOT be edited. Any edits will \
        be\nlost.\n\nYou are splitting a commit into two: tqvkutmr 77a54e66 two things\n";
    let trees = Trees::new(&[], &[("a", "1\n")]);
    for (side, note) in [("right", RIGHT_NOTE), ("output", NOTE)] {
        fs::write(trees.root(side).join("JJ-INSTRUCTIONS"), note).expect("written");
    }
    let tree = trees.read();
    let found: Vec<_> = tree.entries().iter().map(Entry::path).collect();
    assert_eq!(found, [Path::new("a")]);
    assert!(tree.instructions().is_some_and(|note| note.starts_with("You are splitting")));
}
