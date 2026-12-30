//! `describe_commit`, `commit_working_copy` and `undo_operation`. The expected graphs and
//! operation names are those of jj 0.48 for the same commands.

use std::error::Error as _;

use vcs::{CommitId, VcsError};
use vcs_jj::JjRepository;
use vcs_jj::config::ConfigEnv;
use vcs_jj::testing::{Committed, Fixture};

fn open(fixture: &Fixture) -> JjRepository {
    fixture.open().with_config(ConfigEnv::default())
}

fn id(commit: &Committed) -> CommitId {
    CommitId::new(commit.commit.clone())
}

fn at(fixture: &Fixture) -> CommitId {
    CommitId::new(fixture.working_copy_id())
}

/// A commit that adds `a.txt`, with an empty `@` on it that is on disk.
fn base(fixture: &Fixture) -> Committed {
    let base = fixture.commit("base\n", &[("a.txt", b"one\n")]);
    fixture.check_out(&[&base]);
    fixture.check_out_to_disk();
    base
}

/// The reason of a refusal. The refusal must write no operation.
fn refusal<T: std::fmt::Debug>(
    fixture: &Fixture,
    write: impl FnOnce() -> Result<T, VcsError>,
) -> String {
    let before = fixture.operation_ids();
    let error = write().expect_err("a refusal");
    assert_eq!(fixture.operation_ids(), before);
    error.source().map_or_else(|| error.to_string(), ToString::to_string)
}

#[test]
fn a_commit_takes_the_files_on_disk_and_leaves_an_empty_working_copy_commit() {
    for fixture in [Fixture::colocated(), Fixture::internal(), Fixture::simple()] {
        let base = base(&fixture);
        fixture.set_bookmark("main", &base);
        let old = fixture.working_copy_commit();
        fixture.write("a.txt", b"two\n");
        let done = open(&fixture)
            .commit_working_copy(&id(&old), "", "first\n\nbody\n\n")
            .expect("the commit is written");
        assert!(!done.stale);
        assert_eq!(fixture.parent_ids(0), [done.commit.as_str()]);
        let new = fixture.working_copy_commit();
        assert_eq!(fixture.description(&new), "");
        // The change of the old `@` holds the message.
        let parent = fixture.latest(&old);
        assert_eq!(id(&parent), done.commit);
        assert_eq!(fixture.description(&parent), "first\n\nbody\n");
        assert_eq!(fixture.tree_text(&parent)["a.txt"], "two\n");
        assert_eq!(fixture.tree_text(&new), fixture.tree_text(&parent));
        assert_eq!(fixture.bookmark("main"), Some(base.commit.clone()));
        assert!(fixture.working_copy_at_head());
        // jj names the commit that the snapshot wrote.
        let name = &fixture.operations()[0].description;
        assert!(name.starts_with("commit "), "{name}");
        assert_eq!(done.operation.as_deref(), Some(fixture.operation_ids()[0].as_str()));
    }
}

/// `jj commit` and `jj bookmark set` make two operations. Here an undo reverses both parts.
#[test]
fn a_commit_moves_a_bookmark_forward_in_the_same_operation() {
    let fixture = Fixture::colocated();
    let base = base(&fixture);
    fixture.set_bookmark("main", &base);
    fixture.write("a.txt", b"two\n");
    let mut repo = open(&fixture);
    let done = repo
        .commit_working_copy_to(&at(&fixture), "", "next", "main")
        .expect("the commit is written");
    assert_eq!(fixture.bookmark("main").as_deref(), Some(done.commit.as_str()));
    assert_eq!(fixture.parent_ids(0), [done.commit.as_str()]);
    let new = open(&fixture)
        .commit_working_copy_to(&at(&fixture), "", "new", "topic")
        .expect("the commit is written");
    assert_eq!(fixture.bookmark("topic").as_deref(), Some(new.commit.as_str()));
    assert_eq!(fixture.bookmark("main").as_deref(), Some(done.commit.as_str()));
    let undo = |operation: Option<String>| {
        open(&fixture).undo_operation(&operation.expect("an operation")).expect("an undo");
    };
    undo(new.operation);
    assert_eq!(fixture.bookmark("topic"), None);
}

/// The bookmark on `@` itself goes along with it.
#[test]
fn a_commit_keeps_the_bookmark_of_the_working_copy_commit() {
    let fixture = Fixture::new();
    base(&fixture);
    fixture.set_bookmark("main", &fixture.working_copy_commit());
    let done = open(&fixture)
        .commit_working_copy_to(&at(&fixture), "", "next", "main")
        .expect("the commit is written");
    assert_eq!(fixture.bookmark("main").as_deref(), Some(done.commit.as_str()));
}

#[test]
fn a_commit_does_not_move_a_bookmark_sideways() {
    let fixture = Fixture::new();
    let base = base(&fixture);
    let side = fixture.commit_on(&[&base], "side\n", &[("b.txt", b"b\n")]);
    fixture.check_out(&[&base]);
    fixture.check_out_to_disk();
    fixture.set_bookmark("main", &side);
    let old = at(&fixture);
    let commit = || open(&fixture).commit_working_copy_to(&old, "", "new", "main");
    assert_eq!(
        refusal(&fixture, commit),
        "the bookmark is not on an ancestor of the commit; nothing is written"
    );
    assert_eq!(fixture.bookmark("main"), Some(side.commit));
}

#[test]
fn git_follows_a_commit() {
    let fixture = Fixture::colocated();
    base(&fixture);
    let done = open(&fixture).commit_working_copy(&at(&fixture), "", "next").expect("a commit");
    assert_eq!(fixture.git_head().as_deref(), Some(done.commit.as_str()));
}

#[test]
fn a_description_goes_to_a_commit_below_others() {
    let fixture = Fixture::new();
    let base = base(&fixture);
    fixture.write("b.txt", b"kept\n");
    let done =
        open(&fixture).describe_commit(&id(&base), "base\n", "renamed").expect("a description");
    assert_eq!(fixture.parent_ids(0), [done.commit.as_str()]);
    assert_eq!(fixture.description(&fixture.latest(&base)), "renamed\n");
    assert_eq!(fixture.tree_text(&fixture.working_copy_commit())["b.txt"], "kept\n");
    let name = format!("describe commit {}", base.commit);
    assert_eq!(fixture.operations()[0].description, name);
}

/// The caller read `@` before the files on disk changed, so its commit is hidden now.
#[test]
fn a_description_goes_to_the_working_copy_commit_after_a_snapshot() {
    let fixture = Fixture::new();
    let before = at(&fixture);
    fixture.write("a.txt", b"new\n");
    let done = open(&fixture).describe_commit(&before, "", "work").expect("a description");
    assert_eq!(fixture.working_copy_id(), done.commit.as_str());
    assert_eq!(fixture.description(&fixture.working_copy_commit()), "work\n");
}

#[test]
fn the_same_description_makes_no_operation() {
    let fixture = Fixture::new();
    let base = base(&fixture);
    let before = fixture.operation_ids();
    let done = open(&fixture).describe_commit(&id(&base), "base\n", "base").expect("no change");
    assert_eq!((done.commit, done.operation), (id(&base), None));
    assert_eq!(fixture.operation_ids(), before);
}

#[test]
fn an_empty_text_removes_the_description() {
    let fixture = Fixture::new();
    let base = base(&fixture);
    open(&fixture).describe_commit(&id(&base), "base\n", " \n").expect("a description");
    assert_eq!(fixture.description(&fixture.latest(&base)), "");
}

#[test]
fn a_write_is_refused_when_the_repository_is_not_as_the_caller_read_it() {
    const CHANGED: &str = "the description changed since it was read; nothing is written";
    const MOVED: &str = "the working-copy commit changed; nothing is written";
    let fixture = Fixture::new();
    let base = base(&fixture);
    let old = at(&fixture);
    let describe = || open(&fixture).describe_commit(&id(&base), "other\n", "new");
    assert_eq!(refusal(&fixture, describe), CHANGED);
    let commit = || open(&fixture).commit_working_copy(&old, "other\n", "new");
    assert_eq!(refusal(&fixture, commit), CHANGED);
    let not_at = || open(&fixture).commit_working_copy(&id(&base), "base\n", "new");
    assert_eq!(refusal(&fixture, not_at), MOVED);
}

#[test]
fn an_immutable_commit_keeps_its_description() {
    let fixture = Fixture::new();
    let base = base(&fixture);
    fixture.set_tag("v1", &base);
    let before = fixture.operation_ids();
    let refused = open(&fixture).describe_commit(&id(&base), "base\n", "new");
    assert!(matches!(refused, Err(VcsError::Immutable(_))), "{refused:?}");
    assert_eq!(fixture.operation_ids(), before);
}

#[test]
fn the_undo_of_a_commit_brings_back_the_working_copy_commit_and_its_files() {
    let fixture = Fixture::new();
    fixture.write("a.txt", b"new\n");
    open(&fixture).describe_commit(&at(&fixture), "", "draft").expect("a description");
    let before = at(&fixture);
    let restored = fixture.operation_ids()[0].clone();
    let done = open(&fixture).commit_working_copy(&before, "draft\n", "done").expect("a commit");
    let operation = done.operation.expect("an operation");
    let undone = open(&fixture).undo_operation(&operation).expect("the commit is undone");
    assert!(!undone.stale);
    assert_eq!(at(&fixture), before);
    assert_eq!(fixture.description(&fixture.working_copy_commit()), "draft\n");
    assert_eq!(std::fs::read(fixture.root().join("a.txt")).expect("a.txt reads"), b"new\n");
    let name = format!("undo: restore to operation {restored}");
    assert_eq!(fixture.operations()[0].description, name);
}

#[test]
fn an_undo_is_refused_after_a_later_operation() {
    let fixture = Fixture::new();
    let base = base(&fixture);
    let done = open(&fixture).describe_commit(&id(&base), "base\n", "new").expect("a write");
    let operation = done.operation.expect("an operation");
    fixture.set_bookmark("later", &fixture.latest(&base));
    assert_eq!(
        refusal(&fixture, || open(&fixture).undo_operation(&operation)),
        "the repository changed since that operation, which is not undone; see jj op log"
    );
}
