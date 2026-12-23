//! `split` on jj: the changes of the working copy, divided between new commits under it or
//! beside it (spec §7.5.6).

use camino::Utf8PathBuf;
use vcs::testing::Entry;
use vcs::{IdKind, VcsError};
use vcs_jj::config::ConfigEnv;
use vcs_jj::testing::{Committed, Fixture, Stored};
use vcs_jj::{
    ChangeKind, JjError, LineSide, LineTo, Placement, SHORT_ID, Split, SplitError, SplitRequest,
};

const BASE_TEXT: &[u8] = b"1\n2\n3\n4\n5\n6\n7\n8\n9\n";
/// `BASE_TEXT` with line 2 and line 8 changed: two hunks.
const TWO_HUNKS: &[u8] = b"1\nTWO\n3\n4\n5\n6\n7\nEIGHT\n9\n";
const BINARY_BEFORE: &[u8] = b"\0\x01before\n";
const BINARY_AFTER: &[u8] = b"\0\x01after\n";

/// `base` holds `a.txt`, `b.txt`, `gone.txt` and `image.bin`. `@` on it changes `a.txt` in
/// two places, `b.txt` once, deletes `gone.txt`, changes `image.bin`, adds `new.txt` and
/// makes `run.sh` executable with one changed line. The files are on disk.
fn working_copy() -> (Fixture, Committed) {
    let fixture = Fixture::new();
    let base = fixture.commit_entries_on(
        &[],
        "base",
        &[
            ("a.txt", Entry::File(BASE_TEXT)),
            ("b.txt", Entry::File(b"x\ny\nz\n")),
            ("gone.txt", Entry::File(b"old\n")),
            ("image.bin", Entry::File(BINARY_BEFORE)),
            ("run.sh", Entry::File(b"#!/bin/sh\necho start\n")),
        ],
    );
    let wc = fixture.commit_over(
        &[&base],
        "work in progress",
        &[
            ("a.txt", Some(Entry::File(TWO_HUNKS))),
            ("b.txt", Some(Entry::File(b"x\nY\nz\n"))),
            ("gone.txt", None),
            ("image.bin", Some(Entry::File(BINARY_AFTER))),
            ("new.txt", Some(Entry::File(b"n1\nn2\n"))),
            ("run.sh", Some(Entry::Executable(b"#!/bin/sh\necho begin\n"))),
        ],
    );
    fixture.edit(&wc);
    fixture.check_out_to_disk();
    (fixture, base)
}

fn request<'a>(commits: &'a [String], to: &'a [(usize, usize)]) -> SplitRequest<'a> {
    SplitRequest {
        rev: None,
        paths: &[],
        commits,
        to,
        lines: &[],
        placement: Placement::UnderWorkingCopy,
        apply: false,
        listed_at: None,
    }
}

fn split(fixture: &Fixture, request: &SplitRequest<'_>) -> Result<Split, VcsError> {
    fixture.open().with_config(ConfigEnv::default()).split(request)
}

fn listed(fixture: &Fixture) -> Split {
    split(fixture, &request(&[], &[])).expect("the changes are listed")
}

/// The listing of the commit that `rev` names.
fn listed_rev(fixture: &Fixture, rev: &str) -> Split {
    split(fixture, &SplitRequest { rev: Some(rev), ..request(&[], &[]) })
        .expect("the changes are listed")
}

fn applied(
    fixture: &Fixture,
    commits: &[&str],
    to: &[(usize, usize)],
    placement: Placement,
) -> Split {
    let commits: Vec<String> = commits.iter().map(|&c| c.to_owned()).collect();
    let operation = listed(fixture).listing;
    let request = SplitRequest {
        placement,
        apply: true,
        listed_at: Some(&operation),
        ..request(&commits, to)
    };
    split(fixture, &request).expect("the split is written")
}

/// Each change's number, path, kind, line ranges and the commit it goes to.
type Row = (usize, String, ChangeKind, Option<[usize; 4]>, Option<usize>);

fn rows(split: &Split) -> Vec<Row> {
    split
        .changes
        .iter()
        .map(|c| {
            let lines =
                c.left.clone().zip(c.right.clone()).map(|(l, r)| [l.start, l.end, r.start, r.end]);
            (c.number, c.path.to_string(), c.kind, lines, c.to)
        })
        .collect()
}

fn error(result: Result<Split, VcsError>) -> String {
    match result {
        Err(VcsError::Backend { source, .. }) => {
            match (source.downcast_ref::<JjError>(), source.downcast_ref::<SplitError>()) {
                (Some(error), _) => error.to_string(),
                (_, Some(error)) => error.to_string(),
                _ => panic!("a JjError or a SplitError, got {source}"),
            }
        }
        Err(other) => panic!("a backend error, got {other}"),
        Ok(_) => panic!("a refusal, got a split"),
    }
}

/// `base` holds `a.txt`. `work` on it changes `a.txt` in two places and adds `w.txt`. `@`,
/// `top` on `work`, adds `top.txt`. The files are on disk.
struct Stack {
    fixture: Fixture,
    work: Committed,
    top: Committed,
}

fn stack() -> Stack {
    let fixture = Fixture::new();
    let base = fixture.commit_entries_on(&[], "base", &[("a.txt", Entry::File(BASE_TEXT))]);
    let work = fixture.commit_over(
        &[&base],
        "work",
        &[("a.txt", Some(Entry::File(TWO_HUNKS))), ("w.txt", Some(Entry::File(b"w\n")))],
    );
    let top = fixture.commit_over(&[&work], "top", &[("top.txt", Some(Entry::File(b"t\n")))]);
    fixture.edit(&top);
    fixture.check_out_to_disk();
    Stack { fixture, work, top }
}

fn file(text: &str) -> Stored {
    Stored::File(text.to_owned())
}

/// The commits the split made, parents first, then `@`, each by the description's first line.
fn chain(fixture: &Fixture) -> Vec<(String, Vec<String>)> {
    let visible = fixture.visible_commits();
    let name = |id: &str| {
        visible
            .iter()
            .find(|v| v.commit.commit == id)
            .map_or_else(|| "root".to_owned(), |v| v.description.clone())
    };
    let mut named: Vec<(String, Vec<String>)> = visible
        .iter()
        .map(|v| (v.description.clone(), v.parents.iter().map(|p| name(p)).collect()))
        .collect();
    named.sort();
    named
}

/// `base` holds `l.txt`, five lines. `@` on it replaces lines 2 and 3 with `A`, `B` and `C`:
/// one hunk, lines 1..3 of the parents' file and 1..4 of `@`'s, from 0.
fn one_hunk(last: &[u8]) -> Fixture {
    let fixture = Fixture::new();
    let mut before = b"1\n2\n3\n4\n5\n".to_vec();
    let mut after = b"1\nA\nB\nC\n4\n5\n".to_vec();
    before.extend_from_slice(last);
    after.extend_from_slice(last);
    let base = fixture.commit_entries_on(&[], "base", &[("l.txt", Entry::File(&before))]);
    let wc =
        fixture.commit_over(&[&base], "work in progress", &[("l.txt", Some(Entry::File(&after)))]);
    fixture.edit(&wc);
    fixture.check_out_to_disk();
    fixture
}

fn line(side: LineSide, lines: std::ops::Range<usize>, commit: usize) -> LineTo {
    LineTo { change: 1, side, lines, commit }
}

/// The split of `fixture` with `to` and `lines`, written.
fn lines_applied(
    fixture: &Fixture,
    commits: &[&str],
    to: &[(usize, usize)],
    lines: &[LineTo],
    placement: Placement,
) -> Result<Split, VcsError> {
    let commits: Vec<String> = commits.iter().map(|&c| c.to_owned()).collect();
    let operation = listed(fixture).listing;
    let request = SplitRequest {
        lines,
        placement,
        apply: true,
        listed_at: Some(&operation),
        ..request(&commits, to)
    };
    split(fixture, &request)
}

/// `name`'s file `path`.
fn text_in(fixture: &Fixture, name: &str, path: &str) -> Stored {
    let commit =
        fixture.visible_commits().into_iter().find(|v| v.description == name).expect("the commit");
    fixture.tree_entries(&commit.commit)[path].clone()
}

/// `base` holds `d.txt`, three lines, and the empty `e.txt`. `@` on it deletes both.
fn deleted_files() -> Fixture {
    let fixture = Fixture::new();
    let base = fixture.commit_entries_on(
        &[],
        "base",
        &[("d.txt", Entry::File(b"1\n2\n3\n")), ("e.txt", Entry::File(b""))],
    );
    let wc = fixture.commit_over(&[&base], "work in progress", &[("d.txt", None), ("e.txt", None)]);
    fixture.edit(&wc);
    fixture.check_out_to_disk();
    fixture
}

mod jj_repo {
    use super::*;

    #[test]
    fn a_deleted_text_file_is_a_hunk_and_a_deleted_empty_file_is_whole() {
        assert_eq!(
            rows(&listed(&deleted_files())),
            [
                (1, "d.txt".into(), ChangeKind::Hunk, Some([0, 3, 0, 0]), None),
                (2, "e.txt".into(), ChangeKind::Deleted, None, None),
            ]
        );
    }

    #[test]
    fn a_deleted_symlink_is_a_whole_deletion() {
        let fixture = Fixture::new();
        let base = fixture.commit_entries_on(&[], "base", &[("link", Entry::Symlink("elsewhere"))]);
        let wc = fixture.commit_over(&[&base], "work in progress", &[("link", None)]);
        fixture.edit(&wc);
        fixture.check_out_to_disk();
        assert_eq!(rows(&listed(&fixture)), [(1, "link".into(), ChangeKind::Deleted, None, None)]);
    }

    #[test]
    fn a_commit_that_takes_some_removed_lines_of_a_deleted_file_keeps_the_others() {
        let fixture = deleted_files();
        let lines = [line(LineSide::Removed, 0..1, 1)];
        lines_applied(&fixture, &["first"], &[], &lines, Placement::UnderWorkingCopy)
            .expect("the split is written");
        assert_eq!(text_in(&fixture, "first", "d.txt"), file("2\n3\n"));
        let at = fixture.tree_entries(&fixture.working_copy_commit());
        assert!(!at.contains_key("d.txt"));
    }

    #[test]
    fn in_parallel_at_keeps_the_removed_lines_of_a_deleted_file_that_stay() {
        let fixture = deleted_files();
        let lines = [line(LineSide::Removed, 0..1, 1)];
        lines_applied(&fixture, &["first"], &[], &lines, Placement::Parallel)
            .expect("the split is written");
        assert_eq!(text_in(&fixture, "first", "d.txt"), file("2\n3\n"));
        assert_eq!(text_in(&fixture, "work in progress", "d.txt"), file("1\n"));
    }

    #[test]
    fn a_commit_that_takes_every_removed_line_of_a_deleted_file_deletes_it() {
        let fixture = deleted_files();
        let lines = [line(LineSide::Removed, 0..3, 1)];
        lines_applied(&fixture, &["first"], &[], &lines, Placement::Parallel)
            .expect("the split is written");
        let first = fixture
            .visible_commits()
            .into_iter()
            .find(|v| v.description == "first")
            .expect("the new commit");
        let entries = fixture.tree_entries(&first.commit);
        assert!(!entries.contains_key("d.txt"));
        assert_eq!(entries["e.txt"], file(""));
        assert_eq!(text_in(&fixture, "work in progress", "d.txt"), file("1\n2\n3\n"));
    }

    #[test]
    fn a_commit_takes_the_removed_lines_it_does_not_take_then_the_added_lines_it_takes() {
        let fixture = one_hunk(b"");
        // Commit 1 takes the removal of 2 and the additions A and C; the hunk stays.
        let lines = [
            line(LineSide::Removed, 1..2, 1),
            line(LineSide::Added, 1..2, 1),
            line(LineSide::Added, 3..4, 1),
        ];
        lines_applied(&fixture, &["first"], &[], &lines, Placement::UnderWorkingCopy)
            .expect("the split is written");
        assert_eq!(text_in(&fixture, "first", "l.txt"), file("1\n3\nA\nC\n4\n5\n"));
        assert_eq!(
            fixture.tree_entries(&fixture.working_copy_commit())["l.txt"],
            file("1\nA\nB\nC\n4\n5\n")
        );
    }

    #[test]
    fn lines_go_into_a_commit_below_the_one_their_hunk_goes_into() {
        let fixture = one_hunk(b"");
        let lines = [line(LineSide::Added, 1..2, 1)];
        lines_applied(
            &fixture,
            &["first", "second"],
            &[(1, 2)],
            &lines,
            Placement::UnderWorkingCopy,
        )
        .expect("the split is written");
        assert_eq!(text_in(&fixture, "first", "l.txt"), file("1\n2\n3\nA\n4\n5\n"));
        assert_eq!(text_in(&fixture, "second", "l.txt"), file("1\nA\nB\nC\n4\n5\n"));
    }

    #[test]
    fn in_parallel_each_commit_takes_only_its_lines_and_at_keeps_the_lines_that_stay() {
        let fixture = one_hunk(b"");
        let lines = [line(LineSide::Added, 1..2, 1), line(LineSide::Added, 3..4, 2)];
        lines_applied(&fixture, &["first", "second"], &[], &lines, Placement::Parallel)
            .expect("the split is written");
        assert_eq!(text_in(&fixture, "first", "l.txt"), file("1\n2\n3\nA\n4\n5\n"));
        assert_eq!(text_in(&fixture, "second", "l.txt"), file("1\n2\n3\nC\n4\n5\n"));
        // @ keeps the removals and B, on the parents.
        assert_eq!(
            fixture.tree_entries(&fixture.working_copy_commit())["l.txt"],
            file("1\nB\n4\n5\n")
        );
    }

    #[test]
    fn a_kept_last_line_without_a_newline_gets_one_before_a_taken_line() {
        let fixture = Fixture::new();
        let base = fixture.commit_entries_on(&[], "base", &[("l.txt", Entry::File(b"a\nold"))]);
        let wc = fixture.commit_over(
            &[&base],
            "work in progress",
            &[("l.txt", Some(Entry::File(b"a\nnew1\nnew2\n")))],
        );
        fixture.edit(&wc);
        fixture.check_out_to_disk();
        let lines = [line(LineSide::Added, 1..2, 1)];
        lines_applied(&fixture, &["first"], &[], &lines, Placement::UnderWorkingCopy)
            .expect("the split is written");
        assert_eq!(text_in(&fixture, "first", "l.txt"), file("a\nold\nnew1\n"));
    }

    #[test]
    fn the_listing_gives_each_hunk_its_line_choices() {
        let fixture = one_hunk(b"");
        let lines = [line(LineSide::Added, 2..4, 1), line(LineSide::Removed, 1..2, 1)];
        let one = ["one".to_owned()];
        let split = split(&fixture, &SplitRequest { lines: &lines, ..request(&one, &[]) })
            .expect("the changes are listed");
        assert_eq!(split.changes[0].lines, lines);
        assert_eq!(rows(&split), [(1, "l.txt".into(), ChangeKind::Hunk, Some([1, 3, 1, 4]), None)]);
    }

    #[test]
    fn line_choices_that_name_nothing_are_refused_before_anything_is_written() {
        let (fixture, _) = working_copy();
        let before = fixture.working_copy_id();
        let refuse = |choice: LineTo| {
            error(lines_applied(&fixture, &["one"], &[(1, 1)], &[choice], Placement::Parallel))
        };
        let on = |change, side, lines: std::ops::Range<usize>, commit| LineTo {
            change,
            side,
            lines,
            commit,
        };
        // Change 1 is the hunk of a.txt at line 1 on both sides; change 5 adds new.txt.
        assert_eq!(
            refuse(on(5, LineSide::Added, 0..1, 1)),
            "change 5 is not a hunk; only a hunk has lines"
        );
        assert_eq!(refuse(on(9, LineSide::Added, 0..1, 1)), "no change 9; there are 7");
        assert_eq!(refuse(on(1, LineSide::Added, 2..3, 1)), "change 1 holds no added line 3");
        assert_eq!(refuse(on(1, LineSide::Removed, 0..2, 1)), "change 1 holds no removed line 1");
        assert_eq!(refuse(on(1, LineSide::Added, 1..3, 1)), "change 1 holds no added line 3");
        assert_eq!(
            refuse(on(1, LineSide::Added, 1..1, 1)),
            "change 1: the range of added lines is empty"
        );
        assert_eq!(refuse(on(1, LineSide::Added, 1..2, 2)), "no commit 2; there are 1");
        assert_eq!(fixture.working_copy_id(), before);
    }

    #[test]
    fn a_commit_that_takes_only_lines_takes_a_change() {
        let fixture = one_hunk(b"");
        let lines = [line(LineSide::Removed, 2..3, 2)];
        let split =
            lines_applied(&fixture, &["first", "second"], &[(1, 1)], &lines, Placement::Parallel)
                .expect("the split is written");
        assert_eq!(split.commits.len(), 2);
        assert_eq!(text_in(&fixture, "second", "l.txt"), file("1\n2\n4\n5\n"));
        assert_eq!(text_in(&fixture, "first", "l.txt"), file("1\n3\nA\nB\nC\n4\n5\n"));
    }

    #[test]
    fn the_listing_numbers_hunks_and_whole_paths_in_path_order() {
        let (fixture, _) = working_copy();
        let split = listed(&fixture);
        assert_eq!(
            rows(&split),
            [
                (1, "a.txt".into(), ChangeKind::Hunk, Some([1, 2, 1, 2]), None),
                (2, "a.txt".into(), ChangeKind::Hunk, Some([7, 8, 7, 8]), None),
                (3, "b.txt".into(), ChangeKind::Hunk, Some([1, 2, 1, 2]), None),
                (4, "gone.txt".into(), ChangeKind::Hunk, Some([0, 1, 0, 0]), None),
                (5, "new.txt".into(), ChangeKind::Added, None, None),
                (6, "run.sh".into(), ChangeKind::Hunk, Some([1, 2, 1, 2]), None),
                (7, "run.sh".into(), ChangeKind::Mode, None, None),
            ]
        );
        assert_eq!(split.skipped, [(Utf8PathBuf::from("image.bin"), "binary file".to_owned())]);
        assert!(!split.state.is_written());
        assert!(!split.has_children);
    }

    #[test]
    fn a_binary_file_added_changed_or_deleted_is_skipped_and_stays() {
        let fixture = Fixture::new();
        let base = fixture.commit_entries_on(
            &[],
            "base",
            &[
                ("gone.bin", Entry::File(BINARY_BEFORE)),
                ("m.bin", Entry::File(BINARY_BEFORE)),
                ("t.txt", Entry::File(b"t\n")),
            ],
        );
        let wc = fixture.commit_over(
            &[&base],
            "work",
            &[
                ("gone.bin", None),
                ("m.bin", Some(Entry::File(BINARY_AFTER))),
                ("new.bin", Some(Entry::File(BINARY_AFTER))),
                ("t.txt", Some(Entry::File(b"T\n"))),
            ],
        );
        fixture.edit(&wc);
        fixture.check_out_to_disk();
        let split = listed(&fixture);
        assert_eq!(rows(&split), [(1, "t.txt".into(), ChangeKind::Hunk, Some([0, 1, 0, 1]), None)]);
        let binary = |path: &str| (Utf8PathBuf::from(path), "binary file".to_owned());
        assert_eq!(split.skipped, [binary("gone.bin"), binary("m.bin"), binary("new.bin")]);
        let tree_before = fixture.tree_entries(&fixture.working_copy_commit());
        applied(&fixture, &["text"], &[(1, 1)], Placement::UnderWorkingCopy);
        let commit = fixture
            .visible_commits()
            .into_iter()
            .find(|v| v.description == "text")
            .expect("the new commit");
        let entries = fixture.tree_entries(&commit.commit);
        let before = Stored::File(String::from_utf8(BINARY_BEFORE.to_vec()).expect("bytes"));
        // The new commit takes the text alone: the binary files stay as the parents hold them.
        assert_eq!(entries["t.txt"], file("T\n"));
        assert_eq!((&entries["gone.bin"], &entries["m.bin"]), (&before, &before));
        assert!(!entries.contains_key("new.bin"));
        assert_eq!(fixture.tree_entries(&fixture.working_copy_commit()), tree_before);
    }

    #[test]
    fn a_split_with_files_past_the_line_limit_moves_the_rest_and_leaves_them() {
        let long = vec![b'\n'; merge_content::ByteLimit::DEFAULT.max_lines() + 1];
        let fixture = Fixture::new();
        let base = fixture.commit_entries_on(
            &[],
            "base",
            &[("cut.txt", Entry::File(&long)), ("grown.txt", Entry::File(b"1\n"))],
        );
        let wc = fixture.commit_over(
            &[&base],
            "work",
            &[
                ("cut.txt", Some(Entry::File(b"1\n"))),
                ("grown.txt", Some(Entry::File(&long))),
                ("new.txt", Some(Entry::File(&long))),
            ],
        );
        fixture.edit(&wc);
        fixture.check_out_to_disk();
        let split = listed(&fixture);
        assert_eq!(rows(&split), [(1, "new.txt".into(), ChangeKind::Added, None, None)]);
        let skipped = |path: &str| (Utf8PathBuf::from(path), "too many lines".to_owned());
        assert_eq!(split.skipped, [skipped("cut.txt"), skipped("grown.txt")]);

        let tree_before = fixture.tree_entries(&fixture.working_copy_commit());
        applied(&fixture, &["new"], &[(1, 1)], Placement::UnderWorkingCopy);
        let commit = fixture
            .visible_commits()
            .into_iter()
            .find(|v| v.description == "new")
            .expect("the new commit");
        let entries = fixture.tree_entries(&commit.commit);
        let long = Stored::File(String::from_utf8(long).expect("line feeds"));
        // The new commit takes the added file alone; the others stay as the parents hold them.
        assert!(entries["new.txt"] == long && entries["cut.txt"] == long);
        assert_eq!(entries["grown.txt"], file("1\n"));
        let tree_after = fixture.tree_entries(&fixture.working_copy_commit());
        assert!(tree_after == tree_before, "@ holds what it held");
        let on_disk = std::fs::read(fixture.root().join("cut.txt")).expect("cut.txt is on disk");
        assert_eq!(on_disk, b"1\n");
    }

    /// A type change skips the path when either side is a binary file, as git does.
    #[test]
    fn a_binary_file_that_a_symlink_replaces_or_replaces_is_skipped() {
        let fixture = Fixture::new();
        let base = fixture.commit_entries_on(
            &[],
            "base",
            &[
                ("a.bin", Entry::File(BINARY_BEFORE)),
                ("b.bin", Entry::Symlink("elsewhere")),
                ("t.txt", Entry::File(b"t\n")),
            ],
        );
        let work = fixture.commit_over(
            &[&base],
            "work",
            &[
                ("a.bin", Some(Entry::Symlink("elsewhere"))),
                ("b.bin", Some(Entry::File(BINARY_AFTER))),
                ("t.txt", Some(Entry::File(b"T\n"))),
            ],
        );
        let split = split(&fixture, &SplitRequest { rev: Some(&work.commit), ..request(&[], &[]) })
            .expect("the changes of work are listed");
        assert_eq!(rows(&split), [(1, "t.txt".into(), ChangeKind::Hunk, Some([0, 1, 0, 1]), None)]);
        let binary = |path: &str| (Utf8PathBuf::from(path), "binary file".to_owned());
        assert_eq!(split.skipped, [binary("a.bin"), binary("b.bin")]);
    }

    #[test]
    fn each_change_carries_its_lines_before_and_after() {
        let (fixture, _) = working_copy();
        let texts: Vec<_> =
            listed(&fixture).changes.into_iter().take(2).map(|c| (c.before, c.after)).collect();
        assert_eq!(
            texts,
            [(b"2\n".to_vec(), b"TWO\n".to_vec()), (b"8\n".to_vec(), b"EIGHT\n".to_vec())]
        );
    }

    #[test]
    fn a_listing_writes_nothing_but_the_snapshot() {
        let (fixture, _) = working_copy();
        let before = fixture.working_copy_id();
        let operations = fixture.operation_count();
        listed(&fixture);
        assert_eq!(fixture.working_copy_id(), before);
        assert!(fixture.operation_count() <= operations + 1);
    }

    #[test]
    fn paths_limit_the_listing() {
        let (fixture, _) = working_copy();
        let paths = [Utf8PathBuf::from("b.txt"), Utf8PathBuf::from("new.txt")];
        let split = split(&fixture, &SplitRequest { paths: &paths, ..request(&[], &[]) })
            .expect("the changes are listed");
        let listed: Vec<_> = rows(&split).into_iter().map(|row| (row.0, row.1)).collect();
        assert_eq!(listed, [(1, "b.txt".to_owned()), (2, "new.txt".to_owned())]);
    }

    /// The report of a write gives the full description of each new commit, body included.
    #[test]
    fn a_written_split_gives_the_full_description_of_each_new_commit() {
        let (fixture, _) = working_copy();
        let message = "Spell out two\n\nThe body tells why.\n";
        let split =
            applied(&fixture, &[message, "second"], &[(1, 1), (2, 2)], Placement::default());
        assert_eq!(split.messages, [message, "second"]);
        assert_eq!(split.commits[0].summary.as_deref(), Some("Spell out two"));
    }

    #[test]
    fn under_the_working_copy_each_commit_holds_its_own_changes_and_those_below() {
        let (fixture, _) = working_copy();
        let wc_before = fixture.working_copy_commit();
        let tree_before = fixture.tree_entries(&wc_before);
        // Commit 1: the first hunk of a.txt and new.txt. Commit 2: the second hunk of a.txt
        // and the deletion. The rest stays in @.
        let split = applied(
            &fixture,
            &["first", "second"],
            &[(1, 1), (5, 1), (2, 2), (4, 2)],
            Placement::UnderWorkingCopy,
        );
        assert!(split.state.is_written());
        assert_eq!(
            chain(&fixture),
            [
                ("base".to_owned(), vec!["root".to_owned()]),
                ("first".to_owned(), vec!["base".to_owned()]),
                ("second".to_owned(), vec!["first".to_owned()]),
                ("work in progress".to_owned(), vec!["second".to_owned()]),
            ]
        );
        let [first, second] = [&split.commits[0], &split.commits[1]];
        let entries = |change: &vcs::ChangeInfo| {
            let commit = fixture
                .visible_commits()
                .into_iter()
                .find(|v| v.commit.commit.starts_with(change.id(IdKind::Commit)))
                .expect("the new commit is visible");
            fixture.tree_entries(&commit.commit)
        };
        let first = entries(first);
        assert_eq!(first["a.txt"], file("1\nTWO\n3\n4\n5\n6\n7\n8\n9\n"));
        assert_eq!(first["new.txt"], file("n1\nn2\n"));
        assert_eq!(first["gone.txt"], file("old\n"));
        assert_eq!(first["b.txt"], file("x\ny\nz\n"));
        let second = entries(second);
        assert_eq!(second["a.txt"], file("1\nTWO\n3\n4\n5\n6\n7\nEIGHT\n9\n"));
        assert!(!second.contains_key("gone.txt"));
        assert_eq!(
            second["image.bin"],
            Stored::File(String::from_utf8(BINARY_BEFORE.to_vec()).expect("bytes"))
        );
        // @ keeps its tree, its change ID and its description.
        let wc = fixture.working_copy_commit();
        assert_eq!(fixture.tree_entries(&wc), tree_before);
        assert_eq!(wc.change_id, wc_before.change_id);
        assert_ne!(wc.commit, wc_before.commit);
        assert_eq!(fixture.operations()[0].description, "split in triad");
    }

    #[test]
    fn the_executable_bit_goes_with_its_mode_change_and_the_text_with_its_hunk() {
        let (fixture, _) = working_copy();
        let split = applied(&fixture, &["bit"], &[(7, 1)], Placement::UnderWorkingCopy);
        let commit = fixture
            .visible_commits()
            .into_iter()
            .find(|v| v.description == "bit")
            .expect("the new commit");
        assert_eq!(
            fixture.tree_entries(&commit.commit)["run.sh"],
            Stored::Executable("#!/bin/sh\necho start\n".to_owned())
        );
        assert_eq!(split.commits.len(), 1);
    }

    #[test]
    fn in_parallel_each_commit_holds_only_its_own_changes_and_at_keeps_the_rest() {
        let (fixture, _) = working_copy();
        applied(&fixture, &["first", "second"], &[(1, 1), (3, 2)], Placement::Parallel);
        assert_eq!(
            chain(&fixture),
            [
                ("base".to_owned(), vec!["root".to_owned()]),
                ("first".to_owned(), vec!["base".to_owned()]),
                ("second".to_owned(), vec!["base".to_owned()]),
                ("work in progress".to_owned(), vec!["base".to_owned()]),
            ]
        );
        let named = |name: &str| {
            let commit = fixture
                .visible_commits()
                .into_iter()
                .find(|v| v.description == name)
                .expect("the commit");
            fixture.tree_entries(&commit.commit)
        };
        assert_eq!(named("first")["a.txt"], file("1\nTWO\n3\n4\n5\n6\n7\n8\n9\n"));
        assert_eq!(named("first")["b.txt"], file("x\ny\nz\n"));
        assert_eq!(named("second")["a.txt"], file("1\n2\n3\n4\n5\n6\n7\n8\n9\n"));
        assert_eq!(named("second")["b.txt"], file("x\nY\nz\n"));
        let at = named("work in progress");
        assert_eq!(at["a.txt"], file("1\n2\n3\n4\n5\n6\n7\nEIGHT\n9\n"));
        assert_eq!(at["b.txt"], file("x\ny\nz\n"));
        assert_eq!(at["new.txt"], file("n1\nn2\n"));
    }

    #[test]
    fn a_parallel_split_of_some_paths_keeps_the_other_changes_in_at() {
        let (fixture, _) = working_copy();
        let before = fixture.tree_entries(&fixture.working_copy_commit());
        let paths = [Utf8PathBuf::from("b.txt")];
        let one = ["one".to_owned()];
        split(
            &fixture,
            &SplitRequest {
                paths: &paths,
                placement: Placement::Parallel,
                apply: true,
                ..request(&one, &[(1, 1)])
            },
        )
        .expect("the split is written");
        let mut expected = before;
        expected.insert("b.txt".to_owned(), file("x\ny\nz\n"));
        assert_eq!(fixture.tree_entries(&fixture.working_copy_commit()), expected);
    }

    #[test]
    fn a_parallel_split_keeps_the_resolution_of_a_skipped_path() {
        let fixture = Fixture::new();
        fixture.three_way("c.txt", [b"base\n", b"left\n", b"right\n"]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("c.txt"), b"resolved\n").expect("c.txt is written");
        std::fs::write(fixture.root().join("d.txt"), b"d\n").expect("d.txt is written");
        applied(&fixture, &["one"], &[(1, 1)], Placement::Parallel);
        let at = fixture.tree_entries(&fixture.working_copy_commit());
        assert_eq!(at["c.txt"], file("resolved\n"));
        assert!(!at.contains_key("d.txt"));
    }

    /// `base` holds the file `node` and `dir/child`. `@` puts a directory in place of the
    /// first and a file in place of the directory `dir`.
    fn replaced_paths() -> Fixture {
        let fixture = Fixture::new();
        let base = fixture.commit_entries_on(
            &[],
            "base",
            &[("node", Entry::File(b"file\n")), ("dir/child", Entry::File(b"child\n"))],
        );
        let wc = fixture.commit_over(
            &[&base],
            "work in progress",
            &[
                ("node", None),
                ("node/child", Some(Entry::File(b"new child\n"))),
                ("dir/child", None),
                ("dir", Some(Entry::File(b"new file\n"))),
            ],
        );
        fixture.edit(&wc);
        fixture.check_out_to_disk();
        fixture
    }

    fn refused(
        fixture: &Fixture,
        paths: &[Utf8PathBuf],
        commits: &[&str],
        to: &[(usize, usize)],
        placement: Placement,
    ) -> String {
        let commits: Vec<String> = commits.iter().map(|&c| c.to_owned()).collect();
        let before = fixture.working_copy_id();
        let request = SplitRequest { paths, placement, apply: true, ..request(&commits, to) };
        let message = error(split(fixture, &request));
        assert_eq!(fixture.working_copy_id(), before);
        message
    }

    fn dragged(path: &str) -> String {
        format!("{path} would change too: move a file and the directory that replaces it together")
    }

    #[test]
    fn a_file_and_the_directory_in_its_place_are_listed_as_two_changes() {
        let listed: Vec<_> =
            rows(&listed(&replaced_paths())).into_iter().map(|row| (row.0, row.1, row.2)).collect();
        assert_eq!(
            listed,
            [
                (1, "dir".into(), ChangeKind::Added),
                (2, "dir/child".into(), ChangeKind::Hunk),
                (3, "node".into(), ChangeKind::Hunk),
                (4, "node/child".into(), ChangeKind::Added),
            ]
        );
    }

    #[test]
    fn an_addition_cannot_leave_behind_the_deletion_that_makes_room_for_it() {
        let fixture = replaced_paths();
        for placement in [Placement::UnderWorkingCopy, Placement::Parallel] {
            let one = |to| refused(&fixture, &[], &["one"], &[(to, 1)], placement);
            assert_eq!(one(4), dragged("node"));
            assert_eq!(one(1), dragged("dir/child"));
        }
    }

    #[test]
    fn in_parallel_a_deletion_cannot_leave_its_replacement_in_at() {
        let fixture = replaced_paths();
        let one = |to| refused(&fixture, &[], &["one"], &[(to, 1)], Placement::Parallel);
        assert_eq!(one(3), dragged("node/child"));
        assert_eq!(one(2), dragged("dir"));
    }

    #[test]
    fn a_chain_takes_the_deletion_below_its_replacement_and_never_above() {
        let fixture = replaced_paths();
        assert_eq!(
            refused(&fixture, &[], &["one", "two"], &[(4, 1), (3, 2)], Placement::UnderWorkingCopy),
            dragged("node")
        );
        applied(&fixture, &["one", "two"], &[(3, 1), (4, 2)], Placement::UnderWorkingCopy);
        let entries = |name: &str| {
            let commit = fixture
                .visible_commits()
                .into_iter()
                .find(|v| v.description == name)
                .expect("the commit");
            fixture.tree_entries(&commit.commit)
        };
        assert_eq!(entries("one").keys().collect::<Vec<_>>(), ["dir/child"]);
        assert_eq!(entries("two")["node/child"], file("new child\n"));
    }

    #[test]
    fn a_replacement_moves_as_one_in_parallel() {
        let fixture = replaced_paths();
        applied(&fixture, &["one"], &[(3, 1), (4, 1)], Placement::Parallel);
        let at = fixture.tree_entries(&fixture.working_copy_commit());
        assert_eq!(at.keys().collect::<Vec<_>>(), ["dir", "node"]);
        assert_eq!(at["node"], file("file\n"));
    }

    #[test]
    fn a_path_filter_cannot_part_a_replacement() {
        let fixture = replaced_paths();
        let paths = [Utf8PathBuf::from("node/child")];
        assert_eq!(
            refused(&fixture, &paths, &["one"], &[(1, 1)], Placement::UnderWorkingCopy),
            dragged("node")
        );
    }

    #[test]
    fn a_change_of_the_executable_bit_alone_is_one_mode_change() {
        let fixture = Fixture::new();
        let base = fixture.commit_entries_on(&[], "base", &[("run.sh", Entry::File(b"go\n"))]);
        let wc = fixture.commit_over(
            &[&base],
            "work in progress",
            &[("run.sh", Some(Entry::Executable(b"go\n")))],
        );
        fixture.edit(&wc);
        fixture.check_out_to_disk();
        assert_eq!(rows(&listed(&fixture)), [(1, "run.sh".into(), ChangeKind::Mode, None, None)]);
        applied(&fixture, &["bit"], &[(1, 1)], Placement::Parallel);
        let commit = fixture
            .visible_commits()
            .into_iter()
            .find(|v| v.description == "bit")
            .expect("the new commit");
        assert_eq!(
            fixture.tree_entries(&commit.commit)["run.sh"],
            Stored::Executable("go\n".to_owned())
        );
        assert_eq!(fixture.tree_entries(&fixture.working_copy_commit())["run.sh"], file("go\n"));
    }

    #[test]
    fn choices_that_name_nothing_are_refused_before_anything_is_written() {
        let (fixture, _) = working_copy();
        let one = ["one".to_owned()];
        let operation = listed(&fixture).listing;
        let write = |to: &[(usize, usize)]| {
            split(
                &fixture,
                &SplitRequest { apply: true, listed_at: Some(&operation), ..request(&one, to) },
            )
        };
        let before = fixture.working_copy_id();
        assert_eq!(error(write(&[(9, 1)])), "no change 9; there are 7");
        assert_eq!(error(write(&[(0, 1)])), "no change 0; there are 7");
        assert_eq!(error(write(&[(1, 2)])), "no commit 2; there are 1");
        assert_eq!(error(write(&[])), "commit 1 takes no change");
        assert_eq!(fixture.working_copy_id(), before);
    }

    #[test]
    fn a_write_after_another_operation_is_refused() {
        let (fixture, _) = working_copy();
        let operation = listed(&fixture).listing;
        std::fs::write(fixture.root().join("b.txt"), b"x\nY\nZ\n").expect("b.txt is written");
        let one = ["one".to_owned()];
        let result = split(
            &fixture,
            &SplitRequest { apply: true, listed_at: Some(&operation), ..request(&one, &[(1, 1)]) },
        );
        assert!(error(result).starts_with("the repository changed since operation"));
    }

    #[test]
    fn parallel_refuses_a_working_copy_with_children() {
        let (fixture, _) = working_copy();
        let wc = fixture.working_copy_commit();
        let child = fixture.commit_over(&[&wc], "child", &[]);
        fixture.edit(&wc);
        let split_listed = listed(&fixture);
        assert!(split_listed.has_children);
        let one = ["one".to_owned()];
        let result = split(
            &fixture,
            &SplitRequest {
                placement: Placement::Parallel,
                apply: true,
                listed_at: Some(&split_listed.listing),
                ..request(&one, &[(1, 1)])
            },
        );
        assert_eq!(
            error(result),
            "@ has children; --parallel splits only a commit without children"
        );
        assert!(fixture.visible_commits().iter().any(|v| v.commit.commit == child.commit));
    }

    #[test]
    fn a_conflicted_path_is_skipped_and_stays() {
        let fixture = Fixture::new();
        // @ is a merge whose parents conflict at c.txt; the resolution on disk changes it.
        fixture.three_way("c.txt", [b"base\n", b"left\n", b"right\n"]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("c.txt"), b"resolved\n").expect("c.txt is written");
        std::fs::write(fixture.root().join("d.txt"), b"d\n").expect("d.txt is written");
        let split = listed(&fixture);
        assert!(split.working_copy);
        assert_eq!(
            split.skipped,
            [(Utf8PathBuf::from("c.txt"), "conflicted in the parents".to_owned())]
        );
        assert_eq!(rows(&split), [(1, "d.txt".into(), ChangeKind::Added, None, None)]);
    }

    #[test]
    fn a_revision_lists_its_own_changes_against_its_parents() {
        let Stack { fixture, work, .. } = stack();
        let split = split(&fixture, &SplitRequest { rev: Some("@-"), ..request(&[], &[]) })
            .expect("the changes of @- are listed");
        assert!(!split.working_copy);
        assert_eq!(split.source.change_id.as_deref(), Some(&work.change_id[..SHORT_ID]));
        assert_eq!(
            rows(&split),
            [
                (1, "a.txt".into(), ChangeKind::Hunk, Some([1, 2, 1, 2]), None),
                (2, "a.txt".into(), ChangeKind::Hunk, Some([7, 8, 7, 8]), None),
                (3, "w.txt".into(), ChangeKind::Added, None, None),
            ]
        );
        assert_eq!(split.written_source, None);
    }

    #[test]
    fn a_revision_under_the_working_copy_splits_under_itself_and_its_descendants_follow() {
        let Stack { fixture, work, top } = stack();
        let tree_of_work = fixture.tree_entries(&work);
        let tree_of_top = fixture.tree_entries(&top);
        let commits = ["first".to_owned()];
        let operation = listed_rev(&fixture, &work.commit).listing;
        let split = split(
            &fixture,
            &SplitRequest {
                rev: Some(&work.commit),
                apply: true,
                listed_at: Some(&operation),
                ..request(&commits, &[(2, 1), (3, 1)])
            },
        )
        .expect("the split of work is written");
        assert_eq!(
            chain(&fixture),
            [
                ("base".to_owned(), vec!["root".to_owned()]),
                ("first".to_owned(), vec!["base".to_owned()]),
                ("top".to_owned(), vec!["work".to_owned()]),
                ("work".to_owned(), vec!["first".to_owned()]),
            ]
        );
        let visible = fixture.visible_commits();
        let named = |description: &str| {
            visible.iter().find(|v| v.description == description).expect("a visible commit")
        };
        let first = fixture.tree_entries(&named("first").commit);
        assert_eq!(first["a.txt"], file("1\n2\n3\n4\n5\n6\n7\nEIGHT\n9\n"));
        assert_eq!(first["w.txt"], file("w\n"));
        // work keeps its tree and change ID; top keeps its tree and stays @.
        let new_work = &named("work").commit;
        assert_eq!(new_work.change_id, work.change_id);
        assert_ne!(new_work.commit, work.commit);
        assert_eq!(fixture.tree_entries(new_work), tree_of_work);
        let wc = fixture.working_copy_commit();
        assert_eq!(wc.change_id, top.change_id);
        assert_eq!(fixture.tree_entries(&wc), tree_of_top);
        let written = split.written_source.expect("the rewritten source");
        assert!(new_work.commit.starts_with(&written.commit), "{written:?}");
        assert_eq!(fixture.operations()[0].description, "split in triad");
    }

    #[test]
    fn relist_names_the_source_by_its_change_id() {
        let Stack { fixture, work, .. } = stack();
        let listed =
            split(&fixture, &SplitRequest { rev: Some(&work.commit), ..request(&[], &[]) })
                .expect("work lists");
        assert_eq!(listed.relist.as_deref(), Some(work.change_id.as_str()));
    }

    /// A divergent change ID names several commits, so a later call names the source by its
    /// commit ID: the one the listing read, or the one the write left.
    #[test]
    fn relist_names_a_divergent_source_by_the_commit_id_it_has_after_the_call() {
        let Stack { fixture, work, .. } = stack();
        let copy = fixture.divergent_copy(&work, &[], "work copy");
        let with = |rev: &str, apply, listed_at| {
            let commits = ["first".to_owned()];
            let to = [(1, 1)];
            let request = SplitRequest {
                rev: Some(rev),
                apply,
                listed_at,
                ..request(if apply { &commits } else { &[] }, if apply { &to } else { &[] })
            };
            split(&fixture, &request)
        };
        let listed = with(&work.commit, false, None).expect("work lists by commit ID");
        assert_eq!(listed.relist.as_deref(), Some(work.commit.as_str()));
        let written = with(&work.commit, true, Some(&listed.listing)).expect("work splits");
        let visible = fixture.visible_commits();
        let rewritten = visible
            .iter()
            .find(|v| v.description == "work")
            .expect("the rewritten work")
            .commit
            .clone();
        assert_ne!(rewritten.commit, work.commit);
        assert_ne!(rewritten.commit, copy.commit);
        assert_eq!(written.relist.as_deref(), Some(rewritten.commit.as_str()));
        let again = with(&rewritten.commit, false, None).expect("the rewritten work lists");
        assert_eq!(again.source_id.as_str(), rewritten.commit);
    }

    /// A later operation rewrote the commit the ID names. A write into it would make the
    /// change one version more, so split refuses it and writes nothing.
    #[test]
    fn a_hidden_source_is_refused_and_nothing_is_written() {
        let Stack { fixture, work, .. } = stack();
        fixture.divergent_copy(&work, &[], "work copy");
        fixture.amend_entries(
            &work,
            &[("a.txt", Entry::File(TWO_HUNKS)), ("w.txt", Entry::File(b"W\n"))],
        );
        fixture.check_out_to_disk();
        let before = fixture.visible_commits();
        let commits = ["first".to_owned()];
        let rev = Some(work.commit.as_str());
        let listing = split(&fixture, &SplitRequest { rev, ..request(&[], &[]) });
        let hidden = format!(
            "{} names a hidden commit: a later operation rewrote or abandoned it",
            work.commit
        );
        assert_eq!(error(listing), hidden);
        let write = SplitRequest { rev, apply: true, ..request(&commits, &[(1, 1)]) };
        assert_eq!(error(split(&fixture, &write)), hidden);
        assert_eq!(fixture.visible_commits(), before);
    }

    #[test]
    fn a_revision_that_names_no_commit_or_several_is_refused() {
        let Stack { fixture, .. } = stack();
        let with = |rev| split(&fixture, &SplitRequest { rev: Some(rev), ..request(&[], &[]) });
        assert!(matches!(with("none()"), Err(VcsError::UnknownRevision(rev)) if rev == "none()"),);
        assert!(matches!(with("all()"), Err(VcsError::AmbiguousRevision(rev)) if rev == "all()"),);
    }

    #[test]
    fn an_immutable_revision_is_refused_and_nothing_is_written() {
        let Stack { fixture, work, .. } = stack();
        let dir = tempfile::tempdir().expect("a temporary directory");
        let config = dir.path().join("config.toml");
        let toml = format!("[revset-aliases]\n\"immutable_heads()\" = \"{}\"\n", work.commit);
        std::fs::write(&config, toml).expect("the config is written");
        let environment = std::collections::HashMap::from([(
            "JJ_CONFIG".to_owned(),
            config.to_str().expect("UTF-8").to_owned(),
        )]);
        let mut repo =
            fixture.open().with_config(ConfigEnv { environment, ..ConfigEnv::default() });
        let operation = listed_rev(&fixture, "@-").listing;
        let commits = ["first".to_owned()];
        let refused = repo.split(&SplitRequest {
            rev: Some("@-"),
            apply: true,
            listed_at: Some(&operation),
            ..request(&commits, &[(1, 1)])
        });
        assert!(
            matches!(&refused, Err(VcsError::Immutable(commit)) if work.commit.starts_with(commit.as_str())),
            "{refused:?}"
        );
        assert!(fixture.visible_commits().iter().any(|v| v.commit.commit == work.commit));
    }

    #[test]
    fn parallel_refuses_a_revision_with_children_by_its_change_id() {
        let Stack { fixture, work, .. } = stack();
        let commits = ["one".to_owned()];
        let operation = listed_rev(&fixture, "@-").listing;
        let result = split(
            &fixture,
            &SplitRequest {
                rev: Some("@-"),
                placement: Placement::Parallel,
                apply: true,
                listed_at: Some(&operation),
                ..request(&commits, &[(1, 1)])
            },
        );
        assert_eq!(
            error(result),
            format!(
                "{} has children; --parallel splits only a commit without children",
                &work.change_id[..SHORT_ID]
            )
        );
        assert!(fixture.visible_commits().iter().any(|v| v.commit.commit == work.commit));
    }
}

/// The visible commits, `@` and `a.txt` on disk.
fn state(fixture: &Fixture) -> (Vec<String>, String, Vec<u8>) {
    let mut commits: Vec<String> =
        fixture.visible_commits().iter().map(|commit| format!("{commit:?}")).collect();
    commits.sort_unstable();
    let on_disk = std::fs::read(fixture.root().join("a.txt")).expect("a.txt reads");
    (commits, fixture.working_copy_id(), on_disk)
}

fn undo_error(fixture: &Fixture, undone: Result<vcs_jj::Undone, VcsError>) -> String {
    match undone {
        Err(VcsError::Backend { source, .. }) => source.to_string(),
        other => panic!("a refusal, got {other:?} in {}", fixture.root()),
    }
}

#[test]
fn undo_puts_the_commits_and_the_files_back_after_a_split() {
    let (fixture, _) = working_copy();
    let before = listed(&fixture);
    let held = state(&fixture);
    // In parallel the first hunk of a.txt leaves @, so the file on disk changes.
    let split = applied(&fixture, &["first"], &[(1, 1)], Placement::Parallel);
    assert_ne!(state(&fixture), held);
    let undone = fixture
        .open()
        .with_config(ConfigEnv::default())
        .undo_split(&split.operation)
        .expect("the split is undone");
    assert!(!undone.stale);
    assert_eq!(state(&fixture), held);
    assert_eq!(state(&fixture).2, TWO_HUNKS);
    // The name `jj undo` and `jj redo` read.
    let name = format!("undo: restore to operation {}", before.operation);
    assert_eq!(fixture.operations()[0].description, name);
    assert_eq!(rows(&listed(&fixture)), rows(&before));
}

#[test]
fn undo_of_a_split_is_refused_after_any_other_operation() {
    const REFUSED: &str =
        "the repository changed since the split, which is not undone; see jj op log";
    let (fixture, base) = working_copy();
    let open = || fixture.open().with_config(ConfigEnv::default());
    let listing = listed(&fixture);
    assert_eq!(undo_error(&fixture, open().undo_split(&listing.operation)), REFUSED);
    let split = applied(&fixture, &["first"], &[(1, 1)], Placement::UnderWorkingCopy);
    // An absorb's undo takes no split.
    assert_eq!(
        undo_error(&fixture, open().undo_absorb(&split.operation)),
        "the repository changed since the absorb, which is not undone; see jj op log"
    );
    fixture.set_bookmark("top", &base);
    let held = state(&fixture);
    assert_eq!(undo_error(&fixture, open().undo_split(&split.operation)), REFUSED);
    assert_eq!(state(&fixture), held);
    assert_eq!(fixture.bookmark("top"), Some(base.commit.clone()));
}
