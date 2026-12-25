//! `split` in git: the working tree's changes against `HEAD`, divided between new commits on
//! `HEAD` (spec §7.5.6).

use camino::Utf8PathBuf;
use vcs::split::{ChangeKind, LineSide, LineTo, Placement, Split, SplitRequest, SplitState};
use vcs::{RevSpec, VcsError};
use vcs_git::split::GitSplitError;
use vcs_git::testing::Fixture;

const BASE: &[u8] = b"1\n2\n3\n";
/// `BASE` with line 2 replaced by `A` and `B`: one hunk.
const EDITED: &[u8] = b"1\nA\nB\n3\n";

/// The author and committer of the commits a write makes.
const IDENTITY: &str = "[user]\n\tname = triad\n\temail = triad@example.com\n";

/// A repository on `base` with `files` committed, staged and on disk.
fn checked_out(files: &[(&str, &[u8])]) -> Fixture {
    let fixture = Fixture::new();
    fixture.append_config(IDENTITY);
    fixture.commit("base", files);
    fixture.stage(files);
    for (path, bytes) in files {
        fixture.write(path, bytes);
    }
    fixture
}

fn listing(fixture: &Fixture) -> Split {
    fixture.open().split(&SplitRequest { ..request(&[], &[], &[]) }).expect("listed")
}

fn request<'a>(
    commits: &'a [String],
    to: &'a [(usize, usize)],
    lines: &'a [LineTo],
) -> SplitRequest<'a> {
    SplitRequest {
        rev: None,
        paths: &[],
        commits,
        to,
        lines,
        placement: Placement::UnderWorkingCopy,
        apply: false,
        listed_at: None,
    }
}

/// Each change: its number, path, kind and line ranges.
type Listed = (usize, String, ChangeKind, Option<[usize; 4]>);

fn changes(split: &Split) -> Vec<Listed> {
    split
        .changes
        .iter()
        .map(|change| {
            let lines = change
                .left
                .clone()
                .zip(change.right.clone())
                .map(|(l, r)| [l.start, l.end, r.start, r.end]);
            (change.number, change.path.to_string(), change.kind, lines)
        })
        .collect()
}

fn refusal(result: Result<Split, VcsError>) -> String {
    match result {
        Err(VcsError::Backend { source, .. }) => {
            match (
                source.downcast_ref::<GitSplitError>(),
                source.downcast_ref::<vcs::split::SplitError>(),
            ) {
                (Some(error), _) => error.to_string(),
                (_, Some(error)) => error.to_string(),
                _ => panic!("a GitSplitError or a SplitError, got {source}"),
            }
        }
        other => panic!("a refusal, got {other:?}"),
    }
}

fn git(fixture: &Fixture) -> gix::Repository {
    gix::open(fixture.root()).expect("the repository opens")
}

fn head(fixture: &Fixture) -> gix::ObjectId {
    git(fixture).head_id().expect("HEAD names a commit").detach()
}

/// The commit `id`'s parents and message.
fn commit(fixture: &Fixture, id: gix::ObjectId) -> (Vec<gix::ObjectId>, String) {
    let repo = git(fixture);
    let commit = repo.find_commit(id).expect("the commit");
    let parents = commit.parent_ids().map(gix::Id::detach).collect();
    (parents, commit.message_raw_sloppy().to_string())
}

fn file_in(fixture: &Fixture, id: gix::ObjectId, path: &str) -> Option<Vec<u8>> {
    use vcs::Repository as _;
    let rev = RevSpec::Commit(vcs::CommitId::new(id.to_string()));
    fixture.open().file_at(camino::Utf8Path::new(path), &rev).expect("read")
}

/// Each stage-0 entry of the index: its path and blob.
fn index(fixture: &Fixture) -> Vec<(String, Vec<u8>)> {
    let repo = git(fixture);
    let index = repo.open_index().expect("the index");
    index
        .entries()
        .iter()
        .map(|entry| {
            let blob = repo.find_blob(entry.id).expect("a blob").data.clone();
            (entry.path(&index).to_string(), blob)
        })
        .collect()
}

#[test]
fn the_listing_compares_the_files_on_disk_with_head() {
    let fixture = checked_out(&[("a.txt", BASE), ("b.txt", BASE), (".gitignore", b"*.log\n")]);
    fixture.write("a.txt", EDITED);
    std::fs::remove_file(fixture.root().join("b.txt")).expect("b.txt is removed");
    fixture.write("c.txt", b"new\n");
    fixture.write("x.log", b"ignored\n");
    // Staged, then put back on disk: the working tree holds HEAD's file.
    fixture.stage(&[("a.txt", BASE), ("b.txt", BASE), (".gitignore", b"*.log\n"), ("d.txt", BASE)]);
    let split = listing(&fixture);
    assert_eq!(
        changes(&split),
        [
            (1, "a.txt".to_owned(), ChangeKind::Hunk, Some([1, 2, 1, 3])),
            (2, "b.txt".to_owned(), ChangeKind::Hunk, Some([0, 3, 0, 0])),
            (3, "c.txt".to_owned(), ChangeKind::Added, None),
        ],
        "d.txt is staged, but not on disk"
    );
    assert_eq!(split.changes[0].before, b"2\n");
    assert_eq!(split.changes[0].after, b"A\nB\n");
    assert_eq!(split.state, SplitState::Listed);
    assert!(split.working_copy);
    assert_eq!(split.parents.len(), 1);
    assert_eq!(
        split.parents[0].commit,
        head(&fixture).to_string()[..split.parents[0].commit.len()]
    );
    // A listing moves nothing.
    assert_eq!(commit(&fixture, head(&fixture)).1, "base");
}

#[cfg(unix)]
#[test]
fn a_change_of_the_executable_bit_is_a_mode_change_after_the_hunks() {
    let fixture = checked_out(&[("run.sh", BASE)]);
    fixture.write("run.sh", EDITED);
    let path = fixture.root().join("run.sh");
    let mut permissions = std::fs::metadata(&path).expect("metadata").permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    std::fs::set_permissions(&path, permissions).expect("the bit is set");
    assert_eq!(
        changes(&listing(&fixture)),
        [
            (1, "run.sh".to_owned(), ChangeKind::Hunk, Some([1, 2, 1, 3])),
            (2, "run.sh".to_owned(), ChangeKind::Mode, None),
        ]
    );
}

#[test]
fn a_write_puts_a_chain_on_head_moves_the_branch_and_keeps_the_files() {
    let fixture = checked_out(&[("a.txt", BASE), ("b.txt", BASE)]);
    let base = head(&fixture);
    fixture.write("a.txt", EDITED);
    fixture.write("b.txt", b"changed\n");
    fixture.write("c.txt", b"new\n");
    let listed = listing(&fixture);
    // Commit 1 takes B, line 3 of a.txt on disk; commit 2 takes c.txt; b.txt stays.
    let commits = ["Add B".to_owned(), "Add c".to_owned()];
    let lines = [LineTo { change: 1, side: LineSide::Added, lines: 2..3, commit: 1 }];
    let to = [(3, 2)];
    let written = fixture
        .open()
        .split(&SplitRequest {
            apply: true,
            listed_at: Some(&listed.operation),
            ..request(&commits, &to, &lines)
        })
        .expect("written");
    assert_eq!(written.state, SplitState::Written);
    assert_eq!(written.commits.len(), 2);
    assert_eq!(written.messages, ["Add B", "Add c"]);
    let second = head(&fixture);
    let (parents, message) = commit(&fixture, second);
    assert_eq!(message, "Add c");
    let first = parents[0];
    assert_eq!(commit(&fixture, first), (vec![base], "Add B".to_owned()));
    assert_eq!(file_in(&fixture, first, "a.txt").as_deref(), Some(&b"1\n2\nB\n3\n"[..]));
    assert_eq!(file_in(&fixture, first, "c.txt"), None);
    assert_eq!(file_in(&fixture, second, "c.txt").as_deref(), Some(&b"new\n"[..]));
    assert_eq!(file_in(&fixture, second, "b.txt").as_deref(), Some(BASE));
    // The branch moved: HEAD still names it.
    let repo = git(&fixture);
    let branch = repo.head_name().expect("HEAD").expect("a branch");
    assert_eq!(branch.as_bstr(), "refs/heads/main");
    // The files stay; the index holds the last commit.
    assert_eq!(std::fs::read(fixture.root().join("a.txt")).expect("a.txt"), EDITED);
    assert_eq!(std::fs::read(fixture.root().join("b.txt")).expect("b.txt"), b"changed\n");
    assert_eq!(
        index(&fixture),
        [
            ("a.txt".to_owned(), b"1\n2\nB\n3\n".to_vec()),
            ("b.txt".to_owned(), BASE.to_vec()),
            ("c.txt".to_owned(), b"new\n".to_vec()),
        ]
    );
    // What stays is the rest of the working tree.
    assert_eq!(
        changes(&listing(&fixture)),
        [
            (1, "a.txt".to_owned(), ChangeKind::Hunk, Some([1, 2, 1, 2])),
            (2, "b.txt".to_owned(), ChangeKind::Hunk, Some([0, 3, 0, 1])),
        ]
    );
}

#[test]
fn a_detached_head_moves_to_the_last_commit() {
    let fixture = checked_out(&[("a.txt", BASE)]);
    let base = head(&fixture);
    std::fs::write(git(&fixture).path().join("HEAD"), format!("{base}\n")).expect("detached");
    fixture.write("a.txt", EDITED);
    let listed = listing(&fixture);
    let commits = ["Edit".to_owned()];
    fixture
        .open()
        .split(&SplitRequest {
            apply: true,
            listed_at: Some(&listed.operation),
            ..request(&commits, &[(1, 1)], &[])
        })
        .expect("written");
    let repo = git(&fixture);
    assert_eq!(repo.head_name().expect("HEAD"), None, "HEAD stays detached");
    assert_eq!(commit(&fixture, head(&fixture)), (vec![base], "Edit".to_owned()));
    assert_eq!(repo.find_reference("refs/heads/main").expect("main").id().detach(), base);
}

#[test]
fn a_repository_without_a_commit_gets_its_first() {
    let fixture = Fixture::new();
    fixture.append_config(IDENTITY);
    fixture.write("a.txt", BASE);
    let listed = listing(&fixture);
    assert_eq!(changes(&listed), [(1, "a.txt".to_owned(), ChangeKind::Added, None)]);
    assert_eq!(listed.parents, [] as [vcs::ChangeInfo; 0]);
    let commits = ["First".to_owned()];
    fixture
        .open()
        .split(&SplitRequest {
            apply: true,
            listed_at: Some(&listed.operation),
            ..request(&commits, &[(1, 1)], &[])
        })
        .expect("written");
    assert_eq!(commit(&fixture, head(&fixture)), (vec![], "First".to_owned()));
    assert_eq!(file_in(&fixture, head(&fixture), "a.txt").as_deref(), Some(BASE));
}

#[test]
fn a_write_after_the_files_change_is_refused_and_writes_nothing() {
    let fixture = checked_out(&[("a.txt", BASE)]);
    let base = head(&fixture);
    fixture.write("a.txt", EDITED);
    let listed = listing(&fixture);
    assert_eq!(listing(&fixture).operation, listed.operation, "the same files list the same");
    let short = &listed.operation[..vcs_git::split::SHORT_ID];
    let commits = ["Edit".to_owned()];
    let write = |listed_at| {
        fixture.open().split(&SplitRequest {
            listed_at: Some(listed_at),
            ..request(&commits, &[(1, 1)], &[])
        })
    };
    write(short).expect("the printed prefix names the listing");
    assert_eq!(
        refusal(write(&short[..vcs_git::split::SHORT_ID - 1])),
        format!(
            "the working copy changed since listing {}; list the changes again",
            &short[..vcs_git::split::SHORT_ID - 1]
        ),
        "a shorter prefix could name another state"
    );
    fixture.write("a.txt", b"1\nC\n3\n");
    let result = fixture.open().split(&SplitRequest {
        apply: true,
        listed_at: Some(&listed.operation),
        ..request(&commits, &[(1, 1)], &[])
    });
    assert_eq!(
        refusal(result),
        format!(
            "the working copy changed since listing {}; list the changes again",
            &listed.operation[..vcs_git::split::SHORT_ID]
        )
    );
    assert_eq!(head(&fixture), base);
}

#[test]
fn a_split_during_a_merge_or_with_conflicts_or_with_jj_options_is_refused() {
    let fixture = checked_out(&[("a.txt", BASE)]);
    fixture.write("a.txt", EDITED);
    let split = |request: &SplitRequest<'_>| refusal(fixture.open().split(request));
    assert_eq!(
        split(&SplitRequest { rev: Some("HEAD"), ..request(&[], &[], &[]) }),
        "split -r needs a jj repository"
    );
    assert_eq!(
        split(&SplitRequest { placement: Placement::Parallel, ..request(&[], &[], &[]) }),
        "split --parallel needs a jj repository"
    );
    fixture.append_config("[commit]\n\tgpgsign = true\n");
    let commits = ["Edit".to_owned()];
    assert_eq!(
        split(&SplitRequest { apply: true, ..request(&commits, &[(1, 1)], &[]) }),
        "commit.gpgsign is on, and triad cannot sign commits"
    );
    fixture.write_pseudo_ref("MERGE_HEAD", head(&fixture));
    assert_eq!(
        split(&request(&[], &[], &[])),
        "git merge has not finished; finish it or abort it first"
    );
    let conflicted = checked_out(&[("a.txt", BASE)]);
    conflicted.stage_conflicts(
        &[],
        &[(
            "a.txt",
            [None, Some(vcs::testing::Entry::File(BASE)), Some(vcs::testing::Entry::File(EDITED))],
        )],
    );
    assert_eq!(
        refusal(conflicted.open().split(&request(&[], &[], &[]))),
        "the index holds conflicts; resolve them first"
    );
}

#[test]
fn a_choice_that_names_nothing_is_refused() {
    let fixture = checked_out(&[("a.txt", BASE)]);
    fixture.write("a.txt", EDITED);
    let commits = ["Edit".to_owned()];
    assert_eq!(
        refusal(fixture.open().split(&request(&commits, &[(2, 1)], &[]))),
        "no change 2; there are 1"
    );
}

#[test]
fn paths_narrow_the_listing() {
    let fixture = checked_out(&[("a.txt", BASE), ("dir/b.txt", BASE)]);
    fixture.write("a.txt", EDITED);
    fixture.write("dir/b.txt", EDITED);
    let paths = [Utf8PathBuf::from("dir")];
    let split = fixture
        .open()
        .split(&SplitRequest { paths: &paths, ..request(&[], &[], &[]) })
        .expect("listed");
    assert_eq!(
        changes(&split),
        [(1, "dir/b.txt".to_owned(), ChangeKind::Hunk, Some([1, 2, 1, 3]))]
    );
}

/// Write `request`'s choices over a listing of `fixture`.
fn write(fixture: &Fixture, commits: &[String], to: &[(usize, usize)]) -> Result<Split, VcsError> {
    let listed = listing(fixture);
    fixture.open().split(&SplitRequest {
        apply: true,
        listed_at: Some(&listed.operation),
        ..request(commits, to, &[])
    })
}

#[test]
fn a_locked_index_is_an_error_and_head_and_the_index_stay() {
    let fixture = checked_out(&[("a.txt", BASE)]);
    let base = head(&fixture);
    fixture.write("a.txt", EDITED);
    let lock = fixture.write(".git/index.lock", b"");
    let error = write(&fixture, &["Edit a".to_owned()], &[(1, 1)]).expect_err("locked");
    assert!(
        matches!(&error, VcsError::Backend { context, .. } if *context == "writing the index"),
        "{error:?}"
    );
    assert!(lock.exists(), "another program's lock stays");
    assert_eq!(head(&fixture), base);
    assert_eq!(index(&fixture), [("a.txt".to_owned(), BASE.to_vec())]);
    // The write succeeds once the lock goes.
    std::fs::remove_file(lock).expect("the lock is removed");
    write(&fixture, &["Edit a".to_owned()], &[(1, 1)]).expect("written");
    assert_eq!(commit(&fixture, head(&fixture)), (vec![base], "Edit a".to_owned()));
}

/// The clean filter of `a.txt` commits on the branch while the split reads the file, as
/// another program can. The split divided the changes against the commit before.
#[cfg(unix)]
#[test]
fn a_commit_made_while_the_split_reads_the_files_is_refused_and_stays() {
    const ATTRIBUTES: (&str, &[u8]) = (".gitattributes", b"a.txt filter=commits\n");
    let fixture = checked_out(&[ATTRIBUTES, ("a.txt", BASE)]);
    let files: [(&str, &[u8]); 3] = [ATTRIBUTES, ("a.txt", BASE), ("other.txt", b"other\n")];
    let other = fixture.commit_on(&[head(&fixture)], "Add other", &files);
    let branch = fixture.root().join(".git/refs/heads/main");
    fixture.append_config(&format!(
        "[filter \"commits\"]\n\tclean = \"echo {other} > '{branch}' && cat\"\n\trequired = true\n"
    ));
    fixture.write("a.txt", EDITED);
    let error = fixture
        .open()
        .split(&SplitRequest { apply: true, ..request(&["Edit a".to_owned()], &[(1, 1)], &[]) })
        .expect_err("HEAD moved");
    assert!(
        matches!(&error, VcsError::Backend { context, .. } if *context == "moving HEAD"),
        "{error:?}"
    );
    assert_eq!(head(&fixture), other);
    assert_eq!(file_in(&fixture, other, "other.txt").as_deref(), Some(&b"other\n"[..]));
    assert_eq!(index(&fixture).len(), 2, "the index stays");
}

/// Set or clear the immutable flag of `path`, which makes a rename onto it fail.
#[cfg(target_os = "macos")]
fn immutable(path: &camino::Utf8Path, on: bool) {
    let flag = if on { "uchg" } else { "nouchg" };
    let status =
        std::process::Command::new("chflags").arg(flag).arg(path).status().expect("chflags");
    assert!(status.success(), "chflags {flag}");
}

/// The index file is renamed into place after `HEAD` moves. When the rename fails, `HEAD`
/// goes back, and the branch of a repository without a commit is not made.
#[cfg(target_os = "macos")]
#[test]
fn an_index_that_cannot_be_replaced_leaves_head_where_it_was() {
    let with_commit = checked_out(&[("a.txt", BASE)]);
    with_commit.write("a.txt", EDITED);
    let unborn = Fixture::new();
    unborn.append_config(IDENTITY);
    unborn.stage(&[("a.txt", BASE)]);
    unborn.write("a.txt", BASE);
    for fixture in [with_commit, unborn] {
        let repo = git(&fixture);
        let before = repo.head_id().ok().map(gix::Id::detach);
        let index_before = index(&fixture);
        let index_path = fixture.root().join(".git/index");
        immutable(&index_path, true);
        let error = write(&fixture, &["Edit a".to_owned()], &[(1, 1)]).expect_err("refused");
        immutable(&index_path, false);
        assert!(
            matches!(&error, VcsError::Backend { context, .. } if *context == "writing the index"),
            "{error:?}"
        );
        assert_eq!(git(&fixture).head_id().ok().map(gix::Id::detach), before);
        assert_eq!(git(&fixture).find_reference("refs/heads/main").is_ok(), before.is_some());
        assert_eq!(index(&fixture), index_before);
        write(&fixture, &["Edit a".to_owned()], &[(1, 1)]).expect("written");
        assert_eq!(commit(&fixture, head(&fixture)).1, "Edit a");
    }
}

#[cfg(unix)]
#[test]
fn a_mode_change_goes_without_the_hunks_of_its_file() {
    use std::os::unix::fs::PermissionsExt as _;
    let fixture = checked_out(&[("run.sh", BASE)]);
    fixture.write("run.sh", EDITED);
    let path = fixture.root().join("run.sh");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("the bit");
    write(&fixture, &["Make it run".to_owned()], &[(2, 1)]).expect("written");
    let repo = git(&fixture);
    let tree = repo.head_commit().expect("HEAD").tree().expect("a tree");
    let entry = tree.find_entry("run.sh").expect("run.sh");
    assert_eq!(entry.mode().kind(), gix::object::tree::EntryKind::BlobExecutable);
    assert_eq!(repo.find_blob(entry.object_id()).expect("a blob").data, BASE);
}

/// A deleted text file divides by its lines. A deleted empty file is one whole change.
#[test]
fn the_lines_of_a_deleted_file_divide_between_commits() {
    let fixture = checked_out(&[("d.txt", BASE), ("e.txt", b"")]);
    let base = head(&fixture);
    std::fs::remove_file(fixture.root().join("d.txt")).expect("d.txt is removed");
    std::fs::remove_file(fixture.root().join("e.txt")).expect("e.txt is removed");
    let listed = listing(&fixture);
    assert_eq!(
        changes(&listed),
        [
            (1, "d.txt".to_owned(), ChangeKind::Hunk, Some([0, 3, 0, 0])),
            (2, "e.txt".to_owned(), ChangeKind::Deleted, None),
        ]
    );
    // Commit 1 removes line 1, commit 2 removes the other lines and e.txt.
    let commits = ["Remove 1".to_owned(), "Remove the rest".to_owned()];
    let lines = [LineTo { change: 1, side: LineSide::Removed, lines: 0..1, commit: 1 }];
    let lines = [lines[0].clone(), LineTo { lines: 1..3, commit: 2, ..lines[0].clone() }];
    fixture
        .open()
        .split(&SplitRequest {
            apply: true,
            listed_at: Some(&listed.operation),
            ..request(&commits, &[(2, 2)], &lines)
        })
        .expect("written");
    let second = head(&fixture);
    let first = commit(&fixture, second).0[0];
    assert_eq!(commit(&fixture, first).0, [base]);
    assert_eq!(file_in(&fixture, first, "d.txt").as_deref(), Some(&b"2\n3\n"[..]));
    assert_eq!(file_in(&fixture, first, "e.txt").as_deref(), Some(&b""[..]));
    assert_eq!(file_in(&fixture, second, "d.txt"), None);
    assert_eq!(file_in(&fixture, second, "e.txt"), None);
}

/// A tree holds `d` as a file or a directory: a commit cannot take `d/x` and leave `d`.
#[test]
fn a_directory_that_replaces_a_file_goes_with_it() {
    let fixture = checked_out(&[("d", BASE), ("e.txt", BASE)]);
    let base = head(&fixture);
    std::fs::remove_file(fixture.root().join("d")).expect("d is removed");
    fixture.write("d/x", BASE);
    assert_eq!(
        changes(&listing(&fixture)),
        [
            (1, "d".to_owned(), ChangeKind::Hunk, Some([0, 3, 0, 0])),
            (2, "d/x".to_owned(), ChangeKind::Added, None),
        ]
    );
    let commits = ["Add x".to_owned()];
    assert_eq!(
        refusal(write(&fixture, &commits, &[(2, 1)])),
        "d would change too: move a file and the directory that replaces it together"
    );
    assert_eq!(head(&fixture), base);
    write(&fixture, &commits, &[(1, 1), (2, 1)]).expect("written");
    assert_eq!(file_in(&fixture, head(&fixture), "d/x").as_deref(), Some(BASE));
}

/// The hunks are those `git diff` shows: the new block goes before the old one, which a
/// line diff without git's heuristics puts across the old block's lines.
#[test]
fn the_hunks_are_the_ones_git_diff_shows() {
    let before = b"if x {\n    a\n}\n";
    let after = b"if x {\n    b\n}\nif x {\n    a\n}\n";
    let fixture = checked_out(&[("f.rs", before)]);
    fixture.write("f.rs", after);
    assert_eq!(
        changes(&listing(&fixture)),
        [(1, "f.rs".to_owned(), ChangeKind::Hunk, Some([0, 0, 0, 3]))]
    );
}

/// A change that `git add` staged is a change of the files on disk against `HEAD`.
#[test]
fn a_binary_file_added_changed_or_deleted_is_skipped_and_stays() {
    let fixture = checked_out(&[("gone.bin", b"\0old\n"), ("m.bin", b"\0old\n"), ("t.txt", BASE)]);
    std::fs::remove_file(fixture.root().join("gone.bin")).expect("gone.bin is removed");
    fixture.write("m.bin", b"\0new\n");
    fixture.write("new.bin", b"\0new\n");
    fixture.write("t.txt", EDITED);
    let split = listing(&fixture);
    assert_eq!(changes(&split), [(1, "t.txt".to_owned(), ChangeKind::Hunk, Some([1, 2, 1, 3]))]);
    let binary = |path: &str| (camino::Utf8PathBuf::from(path), "binary file".to_owned());
    assert_eq!(split.skipped, [binary("gone.bin"), binary("m.bin"), binary("new.bin")]);
}

/// An added file goes whole, with no line diff, so its lines have no limit.
#[test]
fn a_changed_or_deleted_file_past_the_line_limit_is_skipped_and_an_added_one_is_listed() {
    let long = vec![b'\n'; merge_content::ByteLimit::DEFAULT.max_lines() + 1];
    let fixture = checked_out(&[("cut.txt", &long), ("gone.txt", &long), ("grown.txt", BASE)]);
    fixture.write("cut.txt", BASE);
    std::fs::remove_file(fixture.root().join("gone.txt")).expect("gone.txt is removed");
    fixture.write("grown.txt", &long);
    fixture.write("new.txt", &long);
    let split = listing(&fixture);
    assert_eq!(changes(&split), [(1, "new.txt".to_owned(), ChangeKind::Added, None)]);
    let skipped = |path: &str| (camino::Utf8PathBuf::from(path), "too many lines".to_owned());
    assert_eq!(split.skipped, [skipped("cut.txt"), skipped("gone.txt"), skipped("grown.txt")]);

    fixture
        .open()
        .split(&SplitRequest {
            apply: true,
            listed_at: Some(&split.operation),
            ..request(&["Add new".to_owned()], &[(1, 1)], &[])
        })
        .expect("written");
    // The commit takes the added file alone, and the files on disk stay.
    let long = Some(long);
    let base = Some(BASE.to_vec());
    let written = |path: &str| file_in(&fixture, head(&fixture), path);
    assert!(written("new.txt") == long, "new.txt goes whole");
    assert!(written("cut.txt") == long && written("gone.txt") == long, "HEAD's bytes stay");
    assert_eq!(written("grown.txt"), base);
    let on_disk = |path: &str| std::fs::read(fixture.root().join(path)).ok();
    assert_eq!((on_disk("cut.txt"), on_disk("gone.txt")), (base, None));
    assert!(on_disk("grown.txt") == long && on_disk("new.txt") == long, "the disk is as before");
}

#[test]
fn a_staged_change_is_listed() {
    let fixture = checked_out(&[("a.txt", BASE)]);
    fixture.write("a.txt", EDITED);
    fixture.stage(&[("a.txt", EDITED)]);
    assert_eq!(
        changes(&listing(&fixture)),
        [(1, "a.txt".to_owned(), ChangeKind::Hunk, Some([1, 2, 1, 3]))]
    );
}

/// The refusal of a write that would drop a staged change the files on disk do not hold.
fn staged_only(path: &str) -> String {
    format!("{path} has a staged change that is not on disk; stage or unstage it first")
}

/// A staged change that no commit takes stays staged, also when the file on disk holds
/// `HEAD`'s bytes, as `git commit -- PATH` leaves it.
#[test]
fn a_staged_change_of_a_path_no_commit_takes_stays_staged() {
    let fixture = checked_out(&[("a.txt", BASE), ("b.txt", BASE), ("c.txt", BASE)]);
    fixture.write("a.txt", EDITED);
    fixture.write("c.txt", EDITED);
    fixture.stage(&[("a.txt", BASE), ("b.txt", EDITED), ("c.txt", EDITED)]);
    // b.txt is staged and back to `HEAD` on disk; c.txt is staged and on disk.
    assert_eq!(
        changes(&listing(&fixture)),
        [
            (1, "a.txt".to_owned(), ChangeKind::Hunk, Some([1, 2, 1, 3])),
            (2, "c.txt".to_owned(), ChangeKind::Hunk, Some([1, 2, 1, 3])),
        ]
    );
    write(&fixture, &["Edit a".to_owned()], &[(1, 1)]).expect("written");
    assert_eq!(file_in(&fixture, head(&fixture), "b.txt").as_deref(), Some(BASE));
    assert_eq!(
        index(&fixture),
        [
            ("a.txt".to_owned(), EDITED.to_vec()),
            ("b.txt".to_owned(), EDITED.to_vec()),
            ("c.txt".to_owned(), EDITED.to_vec()),
        ]
    );
}

/// A commit that takes a path replaces its index entry. Where that entry holds bytes that
/// are neither in `HEAD` nor on disk, the write is refused and nothing moves.
#[test]
fn a_write_that_would_drop_a_staged_change_not_on_disk_is_refused() {
    const STAGED: &[u8] = b"1\nstaged\n3\n";
    let fixture = checked_out(&[("a.txt", BASE)]);
    let base = head(&fixture);
    fixture.write("a.txt", EDITED);
    fixture.stage(&[("a.txt", STAGED)]);
    let commits = ["Edit a".to_owned()];
    assert_eq!(refusal(write(&fixture, &commits, &[(1, 1)])), staged_only("a.txt"));
    assert_eq!(head(&fixture), base);
    assert_eq!(index(&fixture), [("a.txt".to_owned(), STAGED.to_vec())]);
    // Staged as on disk, nothing is lost.
    fixture.stage(&[("a.txt", EDITED)]);
    write(&fixture, &commits, &[(1, 1)]).expect("written");
    assert_eq!(index(&fixture), [("a.txt".to_owned(), EDITED.to_vec())]);
}

/// A new file takes the place of a staged file below its path, which the index cannot hold
/// beside it. Where that staged file is not on disk, the write is refused.
#[test]
fn a_new_file_over_a_staged_file_below_it_that_is_not_on_disk_is_refused() {
    let fixture = checked_out(&[("a.txt", BASE)]);
    let base = head(&fixture);
    fixture.write("d", b"file\n");
    fixture.stage(&[("a.txt", BASE), ("d/x", BASE)]);
    assert_eq!(changes(&listing(&fixture)), [(1, "d".to_owned(), ChangeKind::Added, None)]);
    let commits = ["Add d".to_owned()];
    assert_eq!(refusal(write(&fixture, &commits, &[(1, 1)])), staged_only("d/x"));
    assert_eq!(head(&fixture), base);
    assert_eq!(
        index(&fixture),
        [("a.txt".to_owned(), BASE.to_vec()), ("d/x".to_owned(), BASE.to_vec())]
    );
}

/// Each index entry with its skip-worktree flag.
fn skipped_paths(fixture: &Fixture) -> Vec<(String, bool)> {
    use gix::index::entry::Flags;
    let index = git(fixture).open_index().expect("the index");
    index
        .entries()
        .iter()
        .map(|entry| (entry.path(&index).to_string(), entry.flags.contains(Flags::SKIP_WORKTREE)))
        .collect()
}

/// In a sparse checkout, a file outside it keeps its skip-worktree flag, so git does not
/// show it as deleted.
#[test]
fn a_split_keeps_the_files_outside_a_sparse_checkout_out() {
    use gix::index::entry::Flags;
    let fixture = checked_out(&[("a.txt", BASE), ("out.txt", BASE)]);
    let mut index = git(&fixture).open_index().expect("the index");
    let (entries, paths) = index.entries_mut_and_pathbacking();
    for entry in entries.iter_mut().filter(|entry| entry.path_in(paths) == "out.txt") {
        entry.flags.insert(Flags::SKIP_WORKTREE | Flags::EXTENDED);
    }
    index.write(gix::index::write::Options::default()).expect("the index is written");
    std::fs::remove_file(fixture.root().join("out.txt")).expect("out.txt is removed");
    fixture.write("a.txt", EDITED);
    assert_eq!(
        changes(&listing(&fixture)),
        [(1, "a.txt".to_owned(), ChangeKind::Hunk, Some([1, 2, 1, 3]))]
    );
    write(&fixture, &["Edit a".to_owned()], &[(1, 1)]).expect("written");
    assert_eq!(
        skipped_paths(&fixture),
        [("a.txt".to_owned(), false), ("out.txt".to_owned(), true)]
    );
    assert_eq!(changes(&listing(&fixture)), []);
}

/// A staged deletion of a file that is on disk is a staged change that is not on disk.
#[test]
fn a_write_that_would_drop_a_staged_deletion_is_refused() {
    let fixture = checked_out(&[("a.txt", BASE), ("b.txt", BASE)]);
    let base = head(&fixture);
    fixture.write("a.txt", EDITED);
    // `git rm --cached a.txt`: the file stays on disk.
    fixture.stage(&[("b.txt", BASE)]);
    assert_eq!(
        changes(&listing(&fixture)),
        [(1, "a.txt".to_owned(), ChangeKind::Hunk, Some([1, 2, 1, 3]))]
    );
    let commits = ["Edit a".to_owned()];
    assert_eq!(refusal(write(&fixture, &commits, &[(1, 1)])), staged_only("a.txt"));
    assert_eq!(head(&fixture), base);
    assert_eq!(index(&fixture), [("b.txt".to_owned(), BASE.to_vec())]);
}

/// gix cannot compare a sparse index with a tree.
#[test]
fn a_sparse_index_is_refused_with_the_command_that_expands_it() {
    let fixture = checked_out(&[("a.txt", BASE), ("out/x.txt", BASE)]);
    fixture.make_sparse("out");
    std::fs::remove_dir_all(fixture.root().join("out")).expect("out is removed");
    fixture.write("a.txt", EDITED);
    let result = fixture.open().split(&request(&[], &[], &[]));
    match result {
        Err(VcsError::Backend { source, .. }) => assert_eq!(
            source.to_string(),
            "triad cannot read a sparse index; run git sparse-checkout reapply --no-sparse-index"
        ),
        other => panic!("a refusal, got {other:?}"),
    }
}

/// The commit writes a newer index, under which git trusts the size and times of `b.txt`.
#[test]
fn a_write_keeps_an_edit_made_in_the_second_of_the_index_in_view() {
    let fixture = Fixture::new();
    fixture.append_config(IDENTITY);
    let files: &[(&str, &[u8])] = &[("a.txt", b"1\n"), ("b.txt", b"1\n")];
    fixture.commit("base", files);
    fixture.stage_then_edit_in_one_second(files, &[("a.txt", b"2\n"), ("b.txt", b"3\n")]);
    let listed = listing(&fixture);
    let written = fixture
        .open()
        .split(&SplitRequest {
            apply: true,
            listed_at: Some(&listed.operation),
            ..request(&["Set a".to_owned()], &[(1, 1)], &[])
        })
        .expect("written");
    assert_eq!(written.state, SplitState::Written);
    assert_eq!(
        changes(&listing(&fixture)),
        [(1, "b.txt".to_owned(), ChangeKind::Hunk, Some([0, 1, 0, 1]))]
    );
}
