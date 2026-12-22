//! `interdiff` on jj: a change against an earlier version of itself, rebased onto the
//! change's parents (spec §7.5.4).

use std::collections::HashMap;

use camino::Utf8PathBuf;
use vcs::VcsError;
use vcs_jj::config::ConfigEnv;
use vcs_jj::testing::{Committed, Fixture, without_conflict_labels};
use vcs_jj::{Interdiff, InterdiffSide, JjRepository, OldSide};

fn open(fixture: &Fixture) -> JjRepository {
    fixture.open().with_config(ConfigEnv::default())
}

fn interdiff(fixture: &Fixture, since: &str, rev: &str) -> (JjRepository, Interdiff) {
    let mut repo = open(fixture);
    let interdiff = repo.interdiff(since, rev).expect("the interdiff");
    (repo, interdiff)
}

fn paths(repo: &JjRepository, interdiff: &Interdiff) -> Vec<Utf8PathBuf> {
    repo.interdiff_paths(interdiff).expect("the changed paths")
}

fn sides(repo: &JjRepository, interdiff: &Interdiff, path: &str) -> [InterdiffSide; 2] {
    repo.interdiff_sides(interdiff, path.into()).expect("the two sides")
}

fn file(bytes: &[u8]) -> InterdiffSide {
    InterdiffSide::File(bytes.to_vec())
}

/// `parent` holding `a.txt`, `child` on it adding `b.txt`; then `parent` rewritten to hold
/// `a_now`, which rebases `child`. The child before and after the rebase.
fn rebased(fixture: &Fixture, a_now: &[u8]) -> (Committed, Committed) {
    let parent = fixture.commit_on(&[], "parent", &[("a.txt", b"1\n")]);
    let child = fixture.commit_on(&[&parent], "child", &[("a.txt", b"1\n"), ("b.txt", b"x\n")]);
    fixture.amend(&parent, &[("a.txt", a_now)]);
    (child.clone(), fixture.latest(&child))
}

#[test]
fn a_rebase_alone_shows_no_difference() {
    for fixture in [Fixture::colocated(), Fixture::internal()] {
        let (old, new) = rebased(&fixture, b"0\n");
        let (repo, interdiff) = interdiff(&fixture, &old.commit, &new.change_id);
        assert_eq!(interdiff.side, OldSide::Rebased);
        assert_eq!(paths(&repo, &interdiff), Vec::<Utf8PathBuf>::new());
        assert_eq!((interdiff.old.as_str(), interdiff.new.as_str()), (&*old.commit, &*new.commit));
    }
}

#[test]
fn an_edit_after_a_rebase_shows_alone() {
    let fixture = Fixture::new();
    let (old, rebased) = rebased(&fixture, b"0\n");
    let new = fixture.amend(&rebased, &[("a.txt", b"0\n"), ("b.txt", b"y\n")]);
    let (repo, interdiff) = interdiff(&fixture, &old.commit, &new.commit);
    assert_eq!(paths(&repo, &interdiff), [Utf8PathBuf::from("b.txt")]);
    assert_eq!(sides(&repo, &interdiff, "b.txt"), [file(b"x\n"), file(b"y\n")]);
    // The parent's edit sits on both sides.
    assert_eq!(sides(&repo, &interdiff, "a.txt"), [file(b"0\n"), file(b"0\n")]);
}

#[test]
fn with_the_same_parents_the_old_tree_is_compared_as_it_is() {
    let fixture = Fixture::new();
    let parent = fixture.commit_on(&[], "parent", &[("a.txt", b"1\n")]);
    let old = fixture.commit_on(&[&parent], "child", &[("a.txt", b"2\n")]);
    let new = fixture.amend(&old, &[("a.txt", b"3\n")]);
    let (repo, interdiff) = interdiff(&fixture, &old.commit, &new.commit);
    assert_eq!(interdiff.side, OldSide::Version);
    assert_eq!(interdiff.new.as_str(), new.commit);
    assert_eq!(sides(&repo, &interdiff, "a.txt"), [file(b"2\n"), file(b"3\n")]);
}

#[test]
fn a_file_one_version_lacks_is_absent_on_that_side() {
    let fixture = Fixture::new();
    let (old, rebased) = rebased(&fixture, b"0\n");
    let new = fixture.amend(&rebased, &[("a.txt", b"0\n"), ("c.txt", b"c\n")]);
    let (repo, interdiff) = interdiff(&fixture, &old.commit, &new.commit);
    assert_eq!(paths(&repo, &interdiff), [Utf8PathBuf::from("b.txt"), Utf8PathBuf::from("c.txt")]);
    assert_eq!(sides(&repo, &interdiff, "b.txt"), [file(b"x\n"), InterdiffSide::Absent]);
    assert_eq!(sides(&repo, &interdiff, "c.txt"), [InterdiffSide::Absent, file(b"c\n")]);
}

/// jj's `snapshot` markers of the conflict a rebase leaves in `a.txt`: side 1 is the new
/// parent's file, the base the old parent's, side 2 the old change's.
const REBASE_CONFLICT_SNAPSHOT: &str = "<<<<<<<\n+++++++\n3\n-------\n1\n+++++++\n2\n>>>>>>>\n";

/// The old side of the interdiff across a rebase that leaves a conflict in `a.txt`, read
/// under jj's `config`, without its conflict labels; and the new side, which resolves it.
fn rebase_conflict_sides(fixture: &Fixture, config: ConfigEnv) -> (String, InterdiffSide) {
    let parent = fixture.commit_on(&[], "parent", &[("a.txt", b"1\n")]);
    let old = fixture.commit_on(&[&parent], "child", &[("a.txt", b"2\n")]);
    fixture.amend(&parent, &[("a.txt", b"3\n")]);
    let conflicted = fixture.latest(&old);
    let new = fixture.amend(&conflicted, &[("a.txt", b"4\n")]);
    let mut repo = fixture.open().with_config(config);
    let interdiff = repo.interdiff(&old.commit, &new.commit).expect("the interdiff");
    let [left, right] = sides(&repo, &interdiff, "a.txt");
    let InterdiffSide::File(left) = left else { panic!("a file on the left, got {left:?}") };
    (without_conflict_labels(&String::from_utf8(left).expect("UTF-8")), right)
}

#[test]
fn a_conflict_the_rebase_leaves_shows_as_jjs_snapshot_markers() {
    let fixture = Fixture::new();
    let (left, right) = rebase_conflict_sides(&fixture, ConfigEnv::default());
    assert_eq!(left, REBASE_CONFLICT_SNAPSHOT);
    assert_eq!(right, file(b"4\n"));
}

#[test]
fn a_conflict_shows_as_snapshot_markers_whatever_marker_style_the_user_sets() {
    let fixture = Fixture::new();
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "[ui]\nconflict-marker-style = \"diff\"\n").expect("the config");
    let environment =
        HashMap::from([("JJ_CONFIG".to_owned(), path.to_str().expect("UTF-8").to_owned())]);
    let config = ConfigEnv { environment, ..ConfigEnv::default() };
    let (left, _) = rebase_conflict_sides(&fixture, config);
    assert_eq!(left, REBASE_CONFLICT_SNAPSHOT);
}

#[test]
fn an_earlier_version_naming_no_commit_is_refused() {
    let fixture = Fixture::new();
    fixture.commit_on(&[], "one", &[("a.txt", b"1\n")]);
    match open(&fixture).interdiff("none()", "@") {
        Err(VcsError::UnknownRevision(rev)) => assert_eq!(rev, "none()"),
        other => panic!("expected an unknown revision, got {other:?}"),
    }
}

/// The content of each of `terms`, as text.
fn term_texts(terms: &[vcs::ConflictTerm]) -> Vec<&str> {
    terms
        .iter()
        .map(|term| match &term.content {
            vcs::TermContent::File { bytes, .. } => std::str::from_utf8(bytes).expect("UTF-8"),
            other => panic!("a file, got {other:?}"),
        })
        .collect()
}

#[test]
fn the_conflict_a_rebase_leaves_reads_as_its_terms_on_the_old_side() {
    let fixture = Fixture::new();
    let parent = fixture.commit_on(&[], "parent", &[("a.txt", b"1\n"), ("b.txt", b"b\n")]);
    let old = fixture.commit_on(&[&parent], "child", &[("a.txt", b"2\n"), ("b.txt", b"b\n")]);
    fixture.amend(&parent, &[("a.txt", b"3\n"), ("b.txt", b"b\n")]);
    let conflicted = fixture.latest(&old);
    let new = fixture.amend(&conflicted, &[("a.txt", b"4\n"), ("b.txt", b"b\n")]);
    let (repo, interdiff) = interdiff(&fixture, &old.commit, &new.commit);
    let conflict = repo
        .interdiff_conflict(&interdiff, "a.txt".into())
        .expect("it reads")
        .expect("a conflict on the old side");
    // Side 1 is the new parent's file, the base the old parent's, side 2 the old change's.
    assert_eq!(term_texts(&conflict.sides), ["3\n", "2\n"]);
    assert_eq!(term_texts(&conflict.bases), ["1\n"]);
    let resolved = repo.interdiff_conflict(&interdiff, "b.txt".into()).expect("it reads");
    assert_eq!(resolved, None, "b.txt holds a file on the old side");
}
