//! The turn that each write waits for (`docs/embedding.md` § Order the writes).

use std::sync::Arc;

use camino::Utf8Path;
use vcs::testing::Turns;
use vcs::{CommitId, Repository, VcsError};
use vcs_jj::config::ConfigEnv;
use vcs_jj::testing::{Fixture, op_heads_at};
use vcs_jj::{Access, DescribeError, JjRepository};

const FILE: &str = "a.txt";
const EDITED: &[u8] = b"edited\n";

/// The operation heads and the file on disk.
fn state(root: &Utf8Path) -> String {
    let text = std::fs::read_to_string(root.join(FILE)).expect("the file reads");
    format!("{}\n{text}", op_heads_at(root))
}

fn turns(fixture: &Fixture) -> Arc<Turns> {
    let root = fixture.root().to_owned();
    Turns::new(move || state(&root))
}

fn open(root: &Utf8Path, queue: Option<Arc<Turns>>) -> JjRepository {
    let access = Access {
        config: Some(ConfigEnv::default()),
        write_queue: queue.map(|queue| queue as _),
        ..Access::default()
    };
    JjRepository::discover_with(root, access).expect("the repository opens")
}

/// `write` takes one turn, and all that it changes changes in that turn.
fn assert_one_turn(fixture: &Fixture, name: &str, write: impl FnOnce(Arc<Turns>)) {
    let turns = turns(fixture);
    let before = state(fixture.root());
    write(Arc::clone(&turns));
    let after = state(fixture.root());
    assert_ne!(before, after, "{name} writes");
    let taken = turns.taken();
    let [turn] = taken.as_slice() else { panic!("{name}: one turn, got {taken:?}") };
    let root = std::fs::canonicalize(fixture.root()).expect("the root");
    assert_eq!(std::fs::canonicalize(&turn.root).expect("the root of the turn"), root, "{name}");
    assert_eq!(turn.states, [before, after], "{name}");
}

/// A commit that adds [`FILE`], with an empty `@` on it that is on disk.
fn one_commit(fixture: Fixture) -> (Fixture, CommitId) {
    let commit = fixture.commit("first", &[(FILE, b"a\n")]);
    fixture.check_out(&[&commit]);
    fixture.check_out_to_disk();
    let id = CommitId::new(commit.commit);
    (fixture, id)
}

fn both_layouts() -> [(Fixture, CommitId); 2] {
    [Fixture::colocated(), Fixture::internal()].map(one_commit)
}

#[test]
fn each_write_takes_one_turn() {
    for (fixture, first) in both_layouts() {
        let root = fixture.root();
        let edit = |text: &[u8]| fixture.write(FILE, text);

        edit(EDITED);
        assert_one_turn(&fixture, "a snapshot", |queue| {
            open(root, Some(queue)).snapshot().expect("recorded");
        });
        edit(b"saved\n");
        assert_one_turn(&fixture, "a save", |queue| {
            open(root, Some(queue)).record_save(Utf8Path::new(FILE), true).expect("recorded");
        });
        // The write records this edit and rewrites a commit: two operations.
        edit(b"more\n");
        let mut described = None;
        assert_one_turn(&fixture, "a description", |queue| {
            let written = open(root, Some(queue)).describe_commit(&first, "first", "second");
            described = written.expect("described").operation;
        });
        let operation = described.expect("an operation");
        assert_one_turn(&fixture, "an undo", |queue| {
            open(root, Some(queue)).undo_operation(&operation).expect("undone");
        });
    }
}

#[test]
fn a_save_of_a_conflict_takes_one_turn() {
    for fixture in [Fixture::colocated(), Fixture::internal()] {
        let [_, left, right] = fixture.three_way(FILE, [b"a\n", b"left\n", b"right\n"]);
        fixture.check_out(&[&left, &right]);
        fixture.check_out_to_disk();
        let queue = turns(&fixture);
        let save = open(fixture.root(), Some(Arc::clone(&queue)))
            .conflict_save(Utf8Path::new(FILE))
            .expect("the conflict reads")
            .expect("the file has a conflict");
        assert_eq!(queue.taken(), [], "a read takes no turn");

        fixture.write(FILE, b"merged\n");
        let before = state(fixture.root());
        save.save(true).expect("recorded");
        let after = state(fixture.root());
        assert_ne!(before, after);
        let states = || queue.taken().into_iter().map(|turn| turn.states).collect::<Vec<_>>();
        assert_eq!(states(), [[before.clone(), after.clone()]]);

        fixture.write(FILE, b"again\n");
        let again = state(fixture.root());
        save.prepare_removal(true).expect("recorded");
        assert_eq!(states(), [[before, after], [again, state(fixture.root())]]);
    }
}

#[test]
fn an_update_of_a_stale_working_copy_takes_one_turn() {
    for (fixture, _) in both_layouts() {
        let other = fixture.commit("other", &[(FILE, b"other\n")]);
        fixture.check_out(&[&other]);
        assert_one_turn(&fixture, "an update", |queue| {
            let freshness = open(fixture.root(), Some(queue)).update_stale_working_copy();
            assert_eq!(freshness.expect("updated"), vcs_jj::Freshness::Updated);
        });
    }
}

#[test]
fn a_read_takes_a_turn_only_to_merge_operations() {
    let (fixture, _) = one_commit(Fixture::new());
    let base = fixture.commit("base", &[(FILE, b"a\n")]);
    let queue = turns(&fixture);
    let mut repo = open(fixture.root(), Some(Arc::clone(&queue)));
    repo.refresh().expect("read again");
    assert_eq!(queue.taken(), []);

    fixture.diverge_over(&base);
    assert_one_turn(&fixture, "an open", |queue| drop(open(fixture.root(), Some(queue))));

    let base = fixture.commit("another base", &[(FILE, b"a\n")]);
    repo.refresh().expect("read again");
    fixture.diverge_over(&base);
    repo.refresh().expect("read again");
    assert_eq!(queue.taken().len(), 1);
    assert_eq!(fixture.op_heads().len(), 1);
}

/// The host changes the description while the write waits.
#[test]
fn a_write_sees_what_the_host_wrote_before_its_turn() {
    for (fixture, first) in both_layouts() {
        let queue = turns(&fixture);
        let (root, id) = (fixture.root().to_owned(), first.clone());
        queue.write_first(move || {
            let written = open(&root, None).describe_commit(&id, "first", "of the host");
            written.expect("the host writes");
        });
        let mut repo = open(fixture.root(), Some(Arc::clone(&queue)));
        let Err(VcsError::Backend { source, .. }) = repo.describe_commit(&first, "first", "late")
        else {
            panic!("the write is refused");
        };
        assert!(
            matches!(source.downcast_ref(), Some(DescribeError::DescriptionChanged)),
            "{source}"
        );
        let described = fixture.visible_commits();
        assert!(described.iter().any(|commit| commit.description == "of the host"));
        assert_eq!(fixture.op_heads().len(), 1);
    }
}

/// Another host merges the operations while the open waits.
#[test]
fn an_open_merges_nothing_when_another_writer_merged_first() {
    let (fixture, _) = one_commit(Fixture::new());
    let base = fixture.commit("base", &[(FILE, b"a\n")]);
    fixture.diverge_over(&base);
    let queue = turns(&fixture);
    let root = fixture.root().to_owned();
    queue.write_first(move || drop(open(&root, None)));
    drop(open(fixture.root(), Some(Arc::clone(&queue))));
    let taken = queue.taken();
    let [turn] = taken.as_slice() else { panic!("one turn, got {taken:?}") };
    assert_eq!(turn.states[0], turn.states[1]);
}
