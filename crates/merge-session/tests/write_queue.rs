//! Each write of a run waits for its turn in the queue of the run's [`Discovery`]
//! (`docs/embedding.md` § Order the writes).

use std::collections::BTreeMap;
use std::sync::Arc;

use camino::Utf8Path;
use merge_session::edit_tree::TreeError;
use merge_session::git_select::{self, Action};
use merge_session::invocation::Select;
use merge_session::jj_native;
use merge_session::repository::Discovery;
use vcs::split::{Placement, SplitRequest};
use vcs::testing::{Entry, Turns};
use vcs_git::testing::Fixture;

const FILE: &str = "a.txt";

fn state(root: &Utf8Path) -> String {
    let repo = gix::open(root).expect("the repository opens");
    let index = repo.open_index().expect("the index reads");
    let entries: Vec<_> = index.entries().iter().map(|entry| entry.id.to_string()).collect();
    format!("{} {entries:?}", repo.head_id().expect("HEAD names a commit"))
}

/// `write` changes the repository in one turn.
fn assert_one_turn(fixture: &Fixture, write: impl FnOnce(&Discovery)) {
    let root = fixture.root().to_owned();
    let queue = Turns::new(move || state(&root));
    let before = state(fixture.root());
    write(&Discovery::default().with_write_queue(Some(Arc::clone(&queue) as _)));
    let after = state(fixture.root());
    assert_ne!(before, after, "a write");
    let states: Vec<_> = queue.taken().into_iter().map(|turn| turn.states).collect();
    assert_eq!(states, [[before, after]]);
}

fn edited() -> Fixture {
    let fixture = Fixture::new();
    fixture.append_config("[user]\n\tname = triad\n\temail = triad@example.com\n");
    fixture.commit("one", &[(FILE, b"a\n")]);
    fixture.stage(&[(FILE, b"a\n")]);
    fixture.write(FILE, b"b\n");
    fixture
}

#[test]
fn a_split_in_git_waits_for_its_turn() {
    let fixture = edited();
    let request = SplitRequest {
        rev: None,
        paths: &[],
        commits: &["two".to_owned()],
        to: &[(1, 1)],
        lines: &[],
        placement: Placement::UnderWorkingCopy,
        apply: true,
        listed_at: None,
    };
    assert_one_turn(&fixture, |discovery| {
        jj_native::split(fixture.root().as_std_path(), &[], &request, discovery).expect("split");
    });
}

#[test]
fn a_selection_waits_for_its_turn() {
    let fixture = edited();
    assert_one_turn(&fixture, |discovery| {
        let root = fixture.root().as_std_path();
        let select = Select { action: Action::Stage, paths: Vec::new() };
        let selection = git_select::open(root, &select, &mut discovery.find([root]));
        selection.expect("opens").tree.write(&BTreeMap::new()).expect("staged");
    });
}

/// The host edits the file while the stage waits, and does not change the index.
#[test]
fn a_stage_sees_what_the_host_wrote_before_its_turn() {
    let fixture = edited();
    let root = fixture.root().to_owned();
    let queue = Turns::new(move || state(&root));
    let discovery = Discovery::default().with_write_queue(Some(Arc::clone(&queue) as _));
    let root = fixture.root().as_std_path();
    let select = Select { action: Action::Stage, paths: Vec::new() };
    let selection = git_select::open(root, &select, &mut discovery.find([root])).expect("opens");
    let file = root.join(FILE);
    queue.write_first(move || std::fs::write(file, b"of the host\n").expect("the host writes"));
    let before = state(fixture.root());
    let error = selection.tree.write(&BTreeMap::new()).expect_err("refused");
    assert!(matches!(&error, TreeError::FileChanged(path) if path.as_os_str() == FILE), "{error}");
    assert_eq!(state(fixture.root()), before);
}

#[test]
fn a_save_of_a_conflict_in_git_waits_for_its_turn() {
    let fixture = Fixture::new();
    fixture.commit("one", &[(FILE, b"a\n")]);
    let sides: [&[u8]; 3] = [b"a\n", b"left\n", b"right\n"];
    fixture.stage_conflicts(&[], &[(FILE, sides.map(|bytes| Some(Entry::File(bytes))))]);
    fixture.write(FILE, b"merged\n");
    assert_one_turn(&fixture, |discovery| {
        let mut run = discovery.find([fixture.root().as_std_path()]);
        let repo = run.require_mut().expect("the repository opens");
        repo.record_save(Utf8Path::new(FILE), true).expect("staged");
    });
}
