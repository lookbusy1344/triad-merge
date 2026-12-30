//! The turn that each write waits for (`docs/embedding.md` § Order the writes).

use std::sync::Arc;

use camino::{Utf8Path, Utf8PathBuf};
use vcs::split::{Placement, Split, SplitRequest};
use vcs::testing::{Entry, Turns};
use vcs::{Repository, SaveRecord, VcsError};
use vcs_git::GitRepository;
use vcs_git::select::{Action, Pick, SelectError};
use vcs_git::split::GitSplitError;
use vcs_git::testing::Fixture;

const FILE: &str = "a.txt";
const OLD: &[u8] = b"a\n";
const NEW: &[u8] = b"b\n";
const IDENTITY: &str = "[user]\n\tname = triad\n\temail = triad@example.com\n";

/// The commit of `HEAD` and the entries of the index.
fn state(root: &Utf8Path) -> String {
    let repo = gix::open(root).expect("the repository opens");
    let index = repo.open_index().expect("the index reads");
    let head = repo.head_id().expect("HEAD names a commit");
    let entries = index.entries().iter();
    let entries: Vec<_> = entries.map(|entry| (entry.stage_raw(), entry.id.to_string())).collect();
    format!("{head} {entries:?}")
}

fn turns(fixture: &Fixture) -> Arc<Turns> {
    let root = fixture.root().to_owned();
    Turns::new(move || state(&root))
}

fn open(fixture: &Fixture, queue: &Arc<Turns>) -> GitRepository {
    fixture.open().with_write_queue(Some(Arc::clone(queue) as _))
}

/// One turn, in which the state changes from `before` to what it is now.
fn assert_one_turn(fixture: &Fixture, queue: &Turns, before: &str) {
    let after = state(fixture.root());
    assert_ne!(before, after, "a write");
    let taken = queue.taken();
    let [turn] = taken.as_slice() else { panic!("one turn, got {taken:?}") };
    let root = std::fs::canonicalize(fixture.root()).expect("the root");
    assert_eq!(std::fs::canonicalize(&turn.root).expect("the root of the turn"), root);
    assert_eq!(turn.states, [before.to_owned(), after]);
}

/// `a.txt` is `OLD` in `HEAD` and the index, and `NEW` on disk.
fn edited() -> Fixture {
    let fixture = Fixture::new();
    fixture.append_config(IDENTITY);
    fixture.commit("one", &[(FILE, OLD)]);
    fixture.stage(&[(FILE, OLD)]);
    fixture.write(FILE, NEW);
    fixture
}

fn conflicted() -> Fixture {
    let fixture = Fixture::new();
    fixture.commit("one", &[(FILE, OLD)]);
    let sides = [OLD, b"left\n", b"right\n"].map(|bytes| Some(Entry::File(bytes)));
    fixture.stage_conflicts(&[], &[(FILE, sides)]);
    fixture.write(FILE, NEW);
    fixture
}

fn split(
    repo: &mut GitRepository,
    commits: &[String],
    listed_at: Option<&str>,
) -> Result<Split, VcsError> {
    repo.split(&SplitRequest {
        rev: None,
        paths: &[],
        commits,
        to: &[(1, 1)][..commits.len()],
        lines: &[],
        placement: Placement::UnderWorkingCopy,
        apply: !commits.is_empty(),
        listed_at,
    })
}

#[test]
fn a_split_takes_one_turn_and_its_listing_none() {
    let fixture = edited();
    let queue = turns(&fixture);
    let mut repo = open(&fixture, &queue);
    let listed = split(&mut repo, &[], None).expect("listed");
    assert_eq!(queue.taken(), []);
    let before = state(fixture.root());
    split(&mut repo, &["two".to_owned()], Some(&listed.listing)).expect("split");
    assert_one_turn(&fixture, &queue, &before);
}

/// The host stages the file and commits it while the split waits.
#[test]
fn a_split_sees_what_the_host_wrote_before_its_turn() {
    let fixture = edited();
    let queue = turns(&fixture);
    let mut repo = open(&fixture, &queue);
    let listed = split(&mut repo, &[], None).expect("listed");
    let root = fixture.root().to_owned();
    queue.write_first(move || {
        let mut host = GitRepository::open(&root).expect("the repository opens");
        split(&mut host, &["of the host".to_owned()], None).expect("the host writes");
    });
    let Err(VcsError::Backend { source, .. }) =
        split(&mut repo, &["late".to_owned()], Some(&listed.listing))
    else {
        panic!("the split is refused");
    };
    assert!(matches!(source.downcast_ref(), Some(GitSplitError::Moved(_))), "{source}");
    let taken = queue.taken();
    let [turn] = taken.as_slice() else { panic!("one turn, got {taken:?}") };
    assert_eq!(turn.states[0], turn.states[1], "the late split writes nothing");
}

#[test]
fn a_save_of_a_selection_takes_one_turn() {
    let fixture = edited();
    let queue = turns(&fixture);
    let repo = open(&fixture, &queue);
    let changes = repo.selectable(Action::Stage, &[]).expect("listed");
    let saver = changes.index_save().expect("read");
    assert_eq!(queue.taken(), []);
    let before = state(fixture.root());
    let pick = Pick::File { bytes: NEW.to_vec(), side: 1 };
    saver.save([Ok::<_, SelectError>((Utf8PathBuf::from(FILE), pick))]).expect("staged");
    assert_one_turn(&fixture, &queue, &before);
}

/// A discard writes files while the hold is there.
#[test]
fn a_hold_of_the_index_keeps_its_turn_until_it_drops() {
    let fixture = edited();
    let queue = turns(&fixture);
    let repo = open(&fixture, &queue);
    let saver = repo.selectable(Action::Discard, &[]).expect("listed").index_save().expect("read");
    let hold = saver.hold([Utf8Path::new(FILE)]).expect("held");
    assert_eq!(queue.taken(), []);
    drop(hold);
    assert_eq!(queue.taken().len(), 1);
}

#[test]
fn a_save_of_a_conflict_takes_one_turn() {
    let path = Utf8Path::new(FILE);

    let fixture = conflicted();
    let queue = turns(&fixture);
    let before = state(fixture.root());
    open(&fixture, &queue).record_save(path, true).expect("staged");
    assert_one_turn(&fixture, &queue, &before);

    let fixture = conflicted();
    let queue = turns(&fixture);
    let save = open(&fixture, &queue).conflict_save(path).expect("read").expect("a conflict");
    assert_eq!(queue.taken(), []);
    let before = state(fixture.root());
    assert_eq!(save.save(true).expect("staged"), SaveRecord::Recorded);
    assert_one_turn(&fixture, &queue, &before);
}
