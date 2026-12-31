//! `parts` and `write_parts`. The expected graphs are those of `jj squash --from --into` and
//! `jj restore --changes-in` of jj 0.48 for the same changes.

use std::error::Error as _;

use camino::Utf8PathBuf;
use merge_content::ByteLimit;
use vcs::VcsError;
use vcs::testing::Entry;
use vcs_jj::config::ConfigEnv;
use vcs_jj::testing::{Committed, Fixture, Stored};
use vcs_jj::{Access, JjRepository, PartSkipped, PathVersion};

const OLD: &[u8] = b"a\nb\nc\nd\ne\n";
const NEW: &[u8] = b"A\nb\nc\nd\nE\n";
/// [`NEW`] with only its first change.
const FIRST: &[u8] = b"A\nb\nc\nd\ne\n";
/// [`NEW`] with only its second change.
const SECOND: &[u8] = b"a\nb\nc\nd\nE\n";

fn open(fixture: &Fixture) -> JjRepository {
    fixture.open().with_config(ConfigEnv::default())
}

fn file(bytes: &[u8]) -> PathVersion {
    PathVersion::File { bytes: bytes.to_vec(), executable: false }
}

fn path(name: &str) -> Utf8PathBuf {
    name.into()
}

/// `base`, then `low` with a file of its own, then `high` with two changes in `a.txt` and a new
/// file, then `@`.
struct Line {
    fixture: Fixture,
    low: Committed,
    high: Committed,
}

fn line() -> Line {
    let fixture = Fixture::colocated();
    let base = fixture.commit("base\n", &[("a.txt", OLD)]);
    let low_files: &[(&str, &[u8])] = &[("a.txt", OLD), ("low.txt", b"low\n")];
    let low = fixture.commit_on(&[&base], "low\n", low_files);
    let high_files: &[(&str, &[u8])] =
        &[("a.txt", NEW), ("low.txt", b"low\n"), ("new.txt", b"new\n")];
    let high = fixture.commit_on(&[&low], "high\n", high_files);
    fixture.check_out(&[&high]);
    fixture.check_out_to_disk();
    Line { fixture, low, high }
}

fn text(fixture: &Fixture, commit: &Committed, name: &str) -> Option<String> {
    fixture.tree_text(&fixture.latest(commit)).remove(name)
}

fn string(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("text")
}

#[test]
fn a_commit_lists_its_changes_against_its_parents() {
    let Line { fixture, low, high } = line();
    let parts = open(&fixture).parts(&high.commit, Some(&low.commit), &[]).expect("the changes");
    let expected = [
        (path("a.txt"), [file(OLD), file(NEW)]),
        (path("new.txt"), [PathVersion::Absent, file(b"new\n")]),
    ];
    assert_eq!(parts.changes, expected);
    assert_eq!(parts.skipped, []);
    let only = open(&fixture).parts(&high.commit, None, &[path("new.txt")]).expect("the changes");
    assert_eq!(only.changes, expected[1..]);
}

#[test]
fn a_part_moves_to_an_ancestor_in_one_operation() {
    let Line { fixture, low, high } = line();
    let mut repo = open(&fixture);
    let parts = repo.parts(&high.commit, Some(&low.commit), &[]).expect("the changes");
    let before = fixture.operation_count();
    let chosen = [(path("a.txt"), file(FIRST)), (path("new.txt"), PathVersion::Absent)];
    let done = repo.write_parts(&parts, &chosen).expect("the write");
    assert!(done.written && !done.stale);
    assert_eq!(fixture.operation_count(), before + 1);
    assert_eq!(fixture.operations()[0].description, "move changes in triad");
    assert_eq!(text(&fixture, &low, "a.txt"), Some(string(FIRST)));
    assert_eq!(text(&fixture, &low, "new.txt"), None);
    assert_eq!(text(&fixture, &high, "a.txt"), Some(string(NEW)));
    assert_eq!(text(&fixture, &high, "new.txt"), Some(string(b"new\n")));
    let latest = fixture.latest(&high);
    assert_eq!(fixture.parents_of(&latest), [fixture.latest(&low).commit]);
    assert_eq!(fixture.description(&latest), "high\n");
    assert!(fixture.working_copy_at_head());
}

/// The destination is above the source, so the source loses the part.
#[test]
fn a_part_moves_to_a_descendant() {
    let Line { fixture, low, high } = line();
    let base = fixture.parents_of(&low);
    let mut repo = open(&fixture);
    let parts = repo.parts(&high.commit, Some("@"), &[]).expect("the changes");
    let chosen = [(path("a.txt"), file(FIRST)), (path("new.txt"), PathVersion::Absent)];
    repo.write_parts(&parts, &chosen).expect("the write");
    assert_eq!(text(&fixture, &high, "a.txt"), Some(string(SECOND)));
    let at = fixture.working_copy_commit();
    assert_eq!(text(&fixture, &at, "a.txt"), Some(string(NEW)));
    assert_eq!(fixture.parents_of(&fixture.latest(&low)), base);
}

/// `jj squash` abandons a source without changes, and joins the two descriptions.
#[test]
fn a_source_that_gives_all_its_changes_goes_away() {
    let Line { fixture, low, high } = line();
    let mut repo = open(&fixture);
    let parts = repo.parts(&high.commit, Some(&low.commit), &[]).expect("the changes");
    let all: Vec<_> =
        parts.changes.iter().map(|(path, [_, after])| (path.clone(), after.clone())).collect();
    repo.write_parts(&parts, &all).expect("the write");
    let low = fixture.latest(&low);
    assert_eq!(fixture.description(&low), "low\n\nhigh\n");
    assert_eq!(
        fixture.parents_of(&fixture.working_copy_commit()),
        std::slice::from_ref(&low.commit)
    );
    assert_eq!(text(&fixture, &low, "a.txt"), Some(string(NEW)));
}

#[test]
fn a_move_of_nothing_writes_nothing() {
    let Line { fixture, low, high } = line();
    let mut repo = open(&fixture);
    let parts = repo.parts(&high.commit, Some(&low.commit), &[]).expect("the changes");
    let before = fixture.operation_ids();
    let chosen = [(path("a.txt"), file(OLD)), (path("new.txt"), PathVersion::Absent)];
    let done = repo.write_parts(&parts, &chosen).expect("no write");
    assert!(!done.written);
    assert_eq!(fixture.operation_ids(), before);
}

#[test]
fn a_restore_gives_the_commit_the_chosen_content() {
    let Line { fixture, high, .. } = line();
    let mut repo = open(&fixture);
    let parts = repo.parts(&high.commit, None, &[]).expect("the changes");
    let chosen = [(path("a.txt"), file(SECOND)), (path("new.txt"), PathVersion::Absent)];
    repo.write_parts(&parts, &chosen).expect("the write");
    assert_eq!(fixture.operations()[0].description, "restore changes in triad");
    assert_eq!(text(&fixture, &high, "a.txt"), Some(string(SECOND)));
    assert_eq!(text(&fixture, &high, "new.txt"), None);
    // The files on disk follow `@`.
    let on_disk = std::fs::read(fixture.root().join("a.txt")).expect("a file");
    assert_eq!(on_disk, SECOND);
}

#[test]
fn a_restore_of_nothing_writes_nothing() {
    let Line { fixture, high, .. } = line();
    let mut repo = open(&fixture);
    let parts = repo.parts(&high.commit, None, &[]).expect("the changes");
    let before = fixture.operation_ids();
    let done = repo.write_parts(&parts, &[(path("a.txt"), file(NEW))]).expect("no write");
    assert!(!done.written);
    assert_eq!(fixture.operation_ids(), before);
}

/// The commit puts the file `a` where its parent has the directory `a`.
#[test]
fn a_file_in_place_of_a_directory_goes_back() {
    let fixture = Fixture::colocated();
    let base = fixture.commit("base\n", &[("a/b", b"b\n"), ("c", b"c\n")]);
    let source = fixture.commit_on(&[&base], "source\n", &[("a", b"file\n"), ("c", b"C\n")]);
    fixture.check_out(&[&source]);
    fixture.check_out_to_disk();
    let mut repo = open(&fixture);
    let parts = repo.parts(&source.commit, None, &[]).expect("the changes");
    let chosen =
        [(path("a"), PathVersion::Absent), (path("a/b"), file(b"b\n")), (path("c"), file(b"C\n"))];
    repo.write_parts(&parts, &chosen).expect("the write");
    assert_eq!(fixture.tree_text(&fixture.latest(&source)), expected_tree());

    // The parent keeps a file of its directory that no choice names.
    let source = fixture.commit_on(&[&base], "other\n", &[("a", b"file\n"), ("c", b"C\n")]);
    fixture.check_out(&[&source]);
    fixture.check_out_to_disk();
    let mut repo = open(&fixture);
    let parts = repo.parts(&source.commit, Some(&base.commit), &[]).expect("the changes");
    let chosen = [(path("a"), PathVersion::Absent), (path("c"), file(b"C\n"))];
    repo.write_parts(&parts, &chosen).expect("the write");
    assert_eq!(fixture.tree_text(&fixture.latest(&base)), expected_tree());
}

fn expected_tree() -> std::collections::BTreeMap<String, String> {
    [("a/b".to_owned(), string(b"b\n")), ("c".to_owned(), string(b"C\n"))].into()
}

#[test]
fn a_path_that_no_choice_names_stays_in_the_source() {
    let Line { fixture, low, high } = line();
    let mut repo = open(&fixture);
    let only = [path("new.txt")];
    let parts = repo.parts(&high.commit, Some(&low.commit), &only).expect("the changes");
    repo.write_parts(&parts, &[(path("new.txt"), file(b"new\n"))]).expect("the write");
    assert_eq!(text(&fixture, &low, "a.txt"), Some(string(OLD)));
    assert_eq!(text(&fixture, &low, "new.txt"), Some(string(b"new\n")));
    assert_eq!(text(&fixture, &high, "a.txt"), Some(string(NEW)));
}

#[test]
fn links_and_executable_files_keep_their_kind() {
    let fixture = Fixture::colocated();
    let base = fixture.commit("base\n", &[("keep.txt", b"keep\n")]);
    let tool = Entry::Executable(b"run\n");
    let entries =
        [("keep.txt", Entry::File(b"keep\n")), ("link", Entry::Symlink("to")), ("tool", tool)];
    let source = fixture.commit_entries_on(&[&base], "source\n", &entries);
    fixture.check_out(&[&source]);
    fixture.check_out_to_disk();
    let mut repo = open(&fixture);
    let parts = repo.parts(&source.commit, Some("@"), &[]).expect("the changes");
    let link = PathVersion::Link("to".to_owned());
    let run = PathVersion::File { bytes: b"run\n".to_vec(), executable: true };
    let expected = [
        (path("link"), [PathVersion::Absent, link.clone()]),
        (path("tool"), [PathVersion::Absent, run.clone()]),
    ];
    assert_eq!(parts.changes, expected);
    repo.write_parts(&parts, &[(path("link"), link), (path("tool"), run)]).expect("the write");
    let entries = fixture.tree_entries(&fixture.working_copy_commit());
    assert_eq!(entries["link"], Stored::Symlink("to".to_owned()));
    assert_eq!(entries["tool"], Stored::Executable("run\n".to_owned()));
}

#[test]
fn a_conflicted_path_and_a_large_file_are_left_out() {
    let fixture = Fixture::colocated();
    let sides = fixture.three_way("a.txt", [b"base\n", b"left\n", b"right\n"]);
    fixture.check_out(&[&sides[0]]);
    fixture.check_out_to_disk();
    let source = fixture.rebase(&sides[2], &sides[1]);
    let parts = open(&fixture).parts(&source.commit, None, &[]).expect("the changes");
    assert_eq!(parts.skipped, [(path("a.txt"), PartSkipped::Conflict)]);
    assert_eq!(parts.changes, []);

    let fixture = Fixture::colocated();
    let base = fixture.commit("base\n", &[("a.txt", OLD)]);
    let large = vec![b'x'; LARGE];
    let high = fixture.commit_on(&[&base], "high\n", &[("a.txt", &large), ("new.txt", b"new\n")]);
    fixture.check_out(&[&high]);
    fixture.check_out_to_disk();
    let mut repo = open_with_a_small_limit(&fixture);
    let parts = repo.parts(&high.commit, None, &[]).expect("the changes");
    assert_eq!(parts.skipped, [(path("a.txt"), PartSkipped::TooLarge)]);
    assert_eq!(parts.changes.len(), 1);
}

const LARGE: usize = 1024 * 1024 + 1;

fn open_with_a_small_limit(fixture: &Fixture) -> JjRepository {
    let access = Access { limit: ByteLimit::from_mib(1).expect("a limit"), ..Access::default() };
    JjRepository::discover_with(fixture.root(), access)
        .expect("a repository")
        .with_config(ConfigEnv::default())
}

const LARGE_WOULD_CHANGE: &str =
    "a/large would change too: move a file and the directory that replaces it together";

/// The commit replaces the file `a` with a directory. One file there is not in the list, so the
/// file `a` cannot take the place of the directory.
#[test]
fn a_restore_that_would_remove_a_skipped_file_is_refused() {
    let large = vec![b'x'; LARGE];
    let fixture = Fixture::colocated();
    let base = fixture.commit("base\n", &[("a", b"file\n")]);
    let source = fixture.commit_on(&[&base], "source\n", &[("a/b", b"b\n"), ("a/large", &large)]);
    fixture.check_out(&[&source]);
    fixture.check_out_to_disk();
    let mut repo = open_with_a_small_limit(&fixture);
    let parts = repo.parts(&source.commit, None, &[]).expect("the changes");
    assert_eq!(parts.skipped, [(path("a/large"), PartSkipped::TooLarge)]);
    let chosen = [(path("a"), file(b"file\n")), (path("a/b"), PathVersion::Absent)];
    let reason = refusal(&fixture, || repo.write_parts(&parts, &chosen));
    assert_eq!(reason, LARGE_WOULD_CHANGE);

    // Without the file `a`, the rest of the choice goes in.
    let chosen = [(path("a"), PathVersion::Absent), (path("a/b"), PathVersion::Absent)];
    repo.write_parts(&parts, &chosen).expect("the write");
    let names: Vec<_> = fixture.tree_text(&fixture.latest(&source)).into_keys().collect();
    assert_eq!(names, ["a/large"]);
}

/// The commit replaces a directory with the file `a`. The removal of one file there is not in
/// the list, so it stays in the source.
#[test]
fn a_move_that_would_remove_a_skipped_file_is_refused() {
    let large = vec![b'x'; LARGE];
    let fixture = Fixture::colocated();
    let base = fixture.commit("base\n", &[("a/b", b"b\n"), ("a/large", &large)]);
    let source = fixture.commit_on(&[&base], "source\n", &[("a", b"file\n")]);
    fixture.check_out(&[&source]);
    fixture.check_out_to_disk();
    let mut repo = open_with_a_small_limit(&fixture);
    let parts = repo.parts(&source.commit, Some(&base.commit), &[]).expect("the changes");
    assert_eq!(parts.skipped, [(path("a/large"), PartSkipped::TooLarge)]);
    let chosen = [(path("a"), file(b"file\n")), (path("a/b"), PathVersion::Absent)];
    let reason = refusal(&fixture, || repo.write_parts(&parts, &chosen));
    assert_eq!(reason, LARGE_WOULD_CHANGE);
}

/// The paths of the request hold `a/b` and not the file `a` that takes the place of `a/`.
#[test]
fn a_restore_that_would_remove_a_file_outside_the_paths_is_refused() {
    let fixture = Fixture::colocated();
    let base = fixture.commit("base\n", &[("a/b", b"b\n")]);
    let source = fixture.commit_on(&[&base], "source\n", &[("a", b"file\n")]);
    fixture.check_out(&[&source]);
    fixture.check_out_to_disk();
    let mut repo = open(&fixture);
    let parts = repo.parts(&source.commit, None, &[path("a/b")]).expect("the changes");
    let reason = refusal(&fixture, || repo.write_parts(&parts, &[(path("a/b"), file(b"b\n"))]));
    assert_eq!(
        reason,
        "a would change too: move a file and the directory that replaces it together"
    );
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
fn a_source_with_other_changes_now_is_refused() {
    let Line { fixture, low, high } = line();
    let mut repo = open(&fixture);
    let parts = repo.parts(&high.commit, Some(&low.commit), &[]).expect("the changes");
    fixture.amend(&high, &[("a.txt", b"later\n")]);
    fixture.check_out_to_disk();
    let reason = refusal(&fixture, || repo.write_parts(&parts, &[(path("a.txt"), file(FIRST))]));
    assert_eq!(reason, "the changes of the commit are different now; nothing is written");
}

/// The parent now makes the change too, so the source changes only `new.txt`. Its content is the
/// same as before.
#[test]
fn a_source_with_a_different_parent_now_is_refused() {
    let Line { fixture, low, high } = line();
    let mut repo = open(&fixture);
    let parts = repo.parts(&high.commit, None, &[]).expect("the changes");
    fixture.amend(&low, &[("a.txt", NEW), ("low.txt", b"low\n")]);
    fixture.check_out_to_disk();
    assert_eq!(text(&fixture, &high, "a.txt"), Some(string(NEW)));
    let reason = refusal(&fixture, || repo.write_parts(&parts, &[(path("a.txt"), file(OLD))]));
    assert_eq!(reason, "the changes of the commit are different now; nothing is written");
}

/// A new description gives the commit a new ID and the same changes.
#[test]
fn a_source_with_a_new_description_is_the_same_source() {
    let Line { fixture, low, high } = line();
    let mut repo = open(&fixture);
    let parts = repo.parts(&high.commit, Some(&low.commit), &[]).expect("the changes");
    let high = fixture.describe_without_git_export(&high, "new text\n");
    repo.write_parts(&parts, &[(path("a.txt"), file(FIRST))]).expect("the write");
    assert_eq!(text(&fixture, &low, "a.txt"), Some(string(FIRST)));
    assert_eq!(fixture.description(&fixture.latest(&high)), "new text\n");
}

#[test]
fn an_immutable_commit_and_the_source_itself_are_refused() {
    let Line { fixture, low, high } = line();
    let same = refusal(&fixture, || open(&fixture).parts(&high.commit, Some(&high.commit), &[]));
    assert_eq!(same, "the source and the destination are the same commit");
    let error = open(&fixture).parts(&low.commit, Some("root()"), &[]).expect_err("a refusal");
    assert!(matches!(error, VcsError::Immutable(_)), "{error}");
}

#[test]
fn an_immutable_commit_gives_its_changes_only_with_the_option() {
    let Line { fixture, low, high } = line();
    fixture.set_tag("v1", &high);
    let error = open(&fixture).parts(&high.commit, Some(&low.commit), &[]).expect_err("a refusal");
    assert!(matches!(error, VcsError::Immutable(_)), "{error}");
    let access = Access { ignores_immutable: true, ..crate::access() };
    let mut repo =
        JjRepository::discover_with(fixture.root(), access).expect("the repository opens");
    let root = repo.parts(&low.commit, Some("root()"), &[]).expect_err("a refusal");
    assert!(matches!(root, VcsError::Immutable(_)), "{root}");
    let parts = repo.parts(&high.commit, Some(&low.commit), &[]).expect("the changes");
    repo.write_parts(&parts, &[(path("a.txt"), file(FIRST))]).expect("the write");
    assert_eq!(text(&fixture, &low, "a.txt"), Some(string(FIRST)));
}
