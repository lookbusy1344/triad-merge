//! Selections from git's versions saved after another program moved on (spec §7.6).

use std::collections::BTreeMap;

use merge_content::ByteLimit;
use merge_core::document::{Command, OutputEnding};
use merge_core::index::RegionIx;
use merge_core::merge3::{LEFT, Source};
use merge_session::EncodedOutput;
use merge_session::edit::Chosen;
use merge_session::edit_tree::{Tree, TreeError};
use merge_session::git_select::{self, Action};
use merge_session::invocation::Select;
use merge_session::repository::Discovery;
use vcs::{Repository as _, RevSpec};
use vcs_git::testing::Fixture;

const OLD: &[u8] = b"a\nb\n";
const NEW: &[u8] = b"a\nB\n";

/// `a.txt` and `b.txt` changed on disk.
fn changed() -> Fixture {
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("a.txt", OLD), ("b.txt", OLD)];
    fixture.commit("one", files);
    fixture.stage(files);
    fixture.write("a.txt", NEW);
    fixture.write("b.txt", NEW);
    fixture
}

fn open(fixture: &Fixture, action: Action) -> Tree {
    let root = fixture.root().as_std_path();
    let mut repo = Discovery::default().find([root]);
    let select = Select { action, paths: Vec::new() };
    git_select::open(root, &select, &mut repo).expect("opens").tree
}

fn dropped(entry: usize) -> BTreeMap<usize, Chosen> {
    BTreeMap::from([(entry, Chosen::Side(LEFT))])
}

fn on_disk(fixture: &Fixture) -> [Vec<u8>; 2] {
    ["a.txt", "b.txt"].map(|path| std::fs::read(fixture.root().join(path)).expect("read"))
}

fn staged(fixture: &Fixture) -> [Vec<u8>; 2] {
    ["a.txt", "b.txt"].map(|path| {
        let held = fixture.open().file_at(path.as_ref(), &RevSpec::Index).expect("read");
        held.expect("staged")
    })
}

/// The index no longer holds what the window showed, so a discard would bring back a version
/// older than the one staged.
#[test]
fn a_discard_after_the_path_was_staged_writes_nothing() {
    let fixture = changed();
    let tree = open(&fixture, Action::Discard);
    fixture.stage(&[("a.txt", OLD), ("b.txt", NEW)]);
    let error = tree.write(&dropped(0)).expect_err("refused");
    assert!(
        matches!(&error, TreeError::IndexChanged(path) if path.as_os_str() == "b.txt"),
        "{error}"
    );
    assert_eq!(on_disk(&fixture), [NEW, NEW]);
}

/// A file edited since the window read it is not what the window shows.
#[test]
fn a_stage_after_the_file_was_edited_writes_nothing() {
    let fixture = changed();
    let tree = open(&fixture, Action::Stage);
    fixture.write("b.txt", b"later\n");
    let error = tree.write(&dropped(0)).expect_err("refused");
    assert!(
        matches!(&error, TreeError::FileChanged(path) if path.as_os_str() == "b.txt"),
        "{error}"
    );
    assert_eq!(staged(&fixture), [OLD, OLD]);
    fixture.write("b.txt", NEW);
    tree.write(&dropped(0)).expect("the file is as it was read");
    assert_eq!(staged(&fixture), [OLD, NEW]);
}

#[test]
fn a_stage_after_a_file_was_removed_or_came_back_writes_nothing() {
    let fixture = changed();
    let b = fixture.root().join("b.txt");
    let refused = |tree: &Tree| {
        let error = tree.write(&BTreeMap::new()).expect_err("refused");
        assert!(
            matches!(&error, TreeError::FileChanged(path) if path.as_os_str() == "b.txt"),
            "{error}"
        );
        assert_eq!(staged(&fixture), [OLD, OLD]);
    };
    let tree = open(&fixture, Action::Stage);
    std::fs::remove_file(&b).expect("removed");
    refused(&tree);
    let tree = open(&fixture, Action::Stage);
    fixture.write("b.txt", NEW);
    refused(&tree);
}

/// The file is past the limit once it grew, so the save refuses without reading it: a read of
/// this one would outlast the test.
#[cfg(unix)]
#[test]
fn a_file_that_grew_past_the_limit_is_refused_unread() {
    const TEBIBYTE: u64 = 1 << 40;
    for action in [Action::Stage, Action::Discard] {
        let fixture = changed();
        let tree = open(&fixture, action);
        let path = fixture.root().join("b.txt");
        let file = std::fs::OpenOptions::new().write(true).open(path).expect("opens");
        file.set_len(TEBIBYTE).expect("a sparse file");
        let error = tree.write(&dropped(0)).expect_err("refused");
        assert!(
            matches!(&error, TreeError::FileChanged(path) if path.as_os_str() == "b.txt"),
            "{action:?}: {error}"
        );
        assert_eq!(staged(&fixture), [OLD, OLD]);
    }
}

/// A named pipe took the file's place: the save refuses it unopened.
#[cfg(unix)]
#[test]
fn a_file_that_became_a_named_pipe_is_refused_unopened() {
    for action in [Action::Stage, Action::Discard] {
        let fixture = changed();
        let tree = open(&fixture, action);
        let path = fixture.root().join("b.txt");
        std::fs::remove_file(&path).expect("removed");
        let made = std::process::Command::new("mkfifo").arg(&path).status().expect("runs");
        assert!(made.success());
        let error = tree.write(&dropped(0)).expect_err("refused");
        assert!(
            matches!(&error, TreeError::FileChanged(path) if path.as_os_str() == "b.txt"),
            "{action:?}: {error}"
        );
        assert_eq!(staged(&fixture), [OLD, OLD]);
    }
}

/// The most bytes of a file in [`joined`], and the length of a line of its versions: two pass
/// the limit and one does not.
const LIMIT_MIB: u64 = 1;
const LINE: usize = 600 << 10;

/// The two versions of a file of one long line, staged and on disk.
fn long_lines() -> [Vec<u8>; 2] {
    (*b"on").map(|byte| [vec![byte; LINE], vec![b'\n']].concat())
}

/// A discard over `fixture`, whose entry `ix` has the versions of [`long_lines`], and the
/// selection that keeps the lines of both.
fn joined(fixture: &Fixture, ix: usize) -> (Tree, BTreeMap<usize, Chosen>) {
    let limit = ByteLimit::from_mib(LIMIT_MIB).expect("a limit");
    let root = fixture.root().as_std_path();
    let mut repo = Discovery::default().with_limit(limit).find([root]);
    let select = Select { action: Action::Discard, paths: Vec::new() };
    let tree = git_select::open(root, &select, &mut repo).expect("opens").tree;
    let mut document = tree.document(ix, limit).expect("reads");
    let keep_old = Command::SetLines {
        region: RegionIx::new(0),
        source: Source::Side(LEFT),
        lines: 0..1,
        picked: true,
    };
    document.apply(keep_old).expect("applies");
    let both = EncodedOutput::new(&document, OutputEnding::Keep).expect("encodes");
    (tree, BTreeMap::from([(ix, Chosen::Edited(both))]))
}

/// Both versions' lines together pass the limit that each keeps to. The file is then as triad
/// wrote it, so a later save goes on.
#[test]
fn a_discard_that_made_a_file_past_the_limit_saves_again() {
    let [old, new] = long_lines();
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", &old)]);
    fixture.stage(&[("a.txt", &old)]);
    fixture.write("a.txt", &new);
    let (tree, both) = joined(&fixture, 0);
    tree.write(&both).expect("writes");
    let on_disk = || std::fs::read(fixture.root().join("a.txt")).expect("read");
    assert!(on_disk() == [old.as_slice(), &new].concat(), "both lines, the old one first");
    tree.write(&dropped(0)).expect("writes again");
    assert!(on_disk() == old, "the staged version");
}

/// A save that fails at one file leaves the files after it as the save before left them, so
/// the next save goes on.
#[cfg(unix)]
#[test]
fn a_discard_goes_on_after_one_that_failed_before_a_file_past_the_limit() {
    use std::os::unix::fs::PermissionsExt as _;
    const READ_ONLY: u32 = 0o555;
    const WRITABLE: u32 = 0o755;
    let [old, new] = long_lines();
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("a/a.txt", OLD), ("b.txt", &old)];
    fixture.commit("one", files);
    fixture.stage(files);
    fixture.write("a/a.txt", NEW);
    fixture.write("b.txt", &new);
    let (tree, both) = joined(&fixture, 1);
    tree.write(&both).expect("writes");
    let dir = fixture.root().join("a");
    let set = |mode| {
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).expect("set");
    };
    set(READ_ONLY);
    let drop_both = BTreeMap::from([0, 1].map(|ix| (ix, Chosen::Side(LEFT))));
    let error = tree.write(&drop_both).expect_err("the directory takes no file");
    set(WRITABLE);
    assert!(
        matches!(&error, TreeError::Write(error) if error.path.ends_with("a/a.txt")),
        "{error}"
    );
    let read = |path: &str| std::fs::read(fixture.root().join(path)).expect("read");
    assert!(read("b.txt") == [old.as_slice(), &new].concat(), "not reached");
    tree.write(&drop_both).expect("writes now");
    assert_eq!(read("a/a.txt"), OLD);
    assert!(read("b.txt") == old, "the staged version");
}

/// An unstage reads no file, so one edited meanwhile does not stop it.
#[test]
fn an_unstage_goes_on_after_the_file_was_edited() {
    let fixture = changed();
    fixture.stage(&[("a.txt", NEW), ("b.txt", NEW)]);
    let tree = open(&fixture, Action::Unstage);
    fixture.write("a.txt", b"later\n");
    tree.write(&dropped(0)).expect("writes");
    assert_eq!(staged(&fixture), [OLD, NEW]);
}

/// The copies hold git's form of a file, and the check compares the file's own.
#[test]
fn a_file_the_clean_filters_change_is_staged() {
    let fixture = changed();
    fixture.append_config("[core]\n\tautocrlf = true\n");
    fixture.write("a.txt", b"a\r\nB\r\n");
    open(&fixture, Action::Stage).write(&BTreeMap::new()).expect("writes");
    assert_eq!(staged(&fixture), [NEW, NEW]);
}

#[test]
fn each_save_of_a_discard_goes_on_from_the_last() {
    let fixture = changed();
    let tree = open(&fixture, Action::Discard);
    tree.write(&dropped(0)).expect("writes");
    assert_eq!(on_disk(&fixture), [OLD, NEW]);
    tree.write(&dropped(1)).expect("writes");
    assert_eq!(on_disk(&fixture), [NEW, OLD]);
}

/// The staged version of `a.txt` comes through a named pipe, which holds the save at its first
/// file until this test has acted as another program.
#[cfg(unix)]
#[test]
fn a_discard_holds_the_index_and_writes_over_no_edit_made_while_it_saves() {
    let fixture = changed();
    let tree = open(&fixture, Action::Discard);
    let other = open(&fixture, Action::Stage);
    let copy = tree.copies().expect("git's versions are copied").join("left").join("a.txt");
    let spare = copy.with_extension("spare");
    std::fs::rename(&copy, &spare).expect("moved");
    let made = std::process::Command::new("mkfifo").arg(&copy).status().expect("runs");
    assert!(made.success());
    let drop_both = BTreeMap::from([0, 1].map(|ix| (ix, Chosen::Side(LEFT))));
    let (saved, staged_meanwhile) = std::thread::scope(|scope| {
        let save = scope.spawn(|| tree.write(&drop_both));
        // The open returns once the save reads the pipe. Its later reads find the file.
        let mut pipe = std::fs::OpenOptions::new().write(true).open(&copy).expect("opens");
        std::fs::rename(&spare, &copy).expect("moved back");
        let staged = other.write(&BTreeMap::new());
        fixture.write("b.txt", b"later\n");
        std::io::Write::write_all(&mut pipe, OLD).expect("written");
        drop(pipe);
        (save.join().expect("no panic"), staged)
    });
    let error = staged_meanwhile.expect_err("the save holds the index's lock");
    assert!(matches!(&error, TreeError::Vcs(_)), "{error}");
    let error = saved.expect_err("b.txt was edited");
    assert!(
        matches!(&error, TreeError::ChangedInSave(path) if path.as_os_str() == "b.txt"),
        "{error}"
    );
    assert_eq!(on_disk(&fixture), [OLD, b"later\n"]);
    assert_eq!(staged(&fixture), [OLD, OLD]);
    open(&fixture, Action::Stage).write(&dropped(0)).expect("the lock is gone");
}

#[cfg(unix)]
#[test]
fn a_discard_checks_the_file_again_after_copying_its_replacement() {
    let fixture = changed();
    let tree = open(&fixture, Action::Discard);
    let copy = tree.copies().expect("git's versions are copied").join("left").join("a.txt");
    let spare = copy.with_extension("spare");
    std::fs::rename(&copy, &spare).expect("moved");
    assert!(std::process::Command::new("mkfifo").arg(&copy).status().expect("runs").success());
    let saved = std::thread::scope(|scope| {
        let save = scope.spawn(|| tree.write(&dropped(0)));
        let mut pipe = std::fs::OpenOptions::new().write(true).open(&copy).expect("opens");
        std::fs::rename(&spare, &copy).expect("moved back");
        fixture.write("a.txt", b"later\n");
        std::io::Write::write_all(&mut pipe, OLD).expect("written");
        drop(pipe);
        save.join().expect("no panic")
    });
    let error = saved.expect_err("the edit survives the copy");
    assert!(
        matches!(&error, TreeError::ChangedInSave(path) if path.as_os_str() == "a.txt"),
        "{error}"
    );
    assert_eq!(on_disk(&fixture), [b"later\n", NEW]);
    assert_eq!(staged(&fixture), [OLD, OLD]);
}
