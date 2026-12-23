//! The sides `diff LEFT RIGHT` opens from `git difftool` and `jj diff --tool`: the working-copy
//! file the right side of `jj diff --tool` stands for, and the temporary copies that open
//! read-only (spec §7.1).

use std::path::{Path, PathBuf};

use merge_core::diff2::Rope;
use merge_core::text::Encoding;
use merge_session::SessionError;
use merge_session::diff_tool::{
    Access, SideSave, Tool, ToolPair, ToolSide, jj_working_copy, read_pair, read_pair_from, save,
};
use merge_session::own_writes::FileText;
use merge_session::repository::RunRepository;
use vcs::Repository;

const PATH: &str = "a.txt";
const NESTED: &str = "src/a.txt";
const PARENT: &[u8] = b"a\nb\n";
const WORKING: &[u8] = b"a\nB\n";
const EDITED: &[u8] = b"a\nB\nc\n";

/// jj's `jj-diff-<random>` directory with `left/<path>` and `right/<path>`.
fn jj_diff_copies(path: &str, [left, right]: [&[u8]; 2]) -> (tempfile::TempDir, [PathBuf; 2]) {
    let dir = tempfile::Builder::new().prefix("jj-diff-").tempdir().expect("a temporary directory");
    let copies = ["left", "right"].map(|side| dir.path().join(side).join(path));
    for (copy, bytes) in copies.iter().zip([left, right]) {
        std::fs::create_dir_all(copy.parent().expect("a directory")).expect("directories");
        std::fs::write(copy, bytes).expect("the copy is written");
    }
    (dir, copies)
}

fn canonical(path: &Path) -> PathBuf {
    dunce::canonicalize(path).expect("the path exists")
}

/// A file in `dir`, `git difftool`'s temporary directory of one side or both: `git-blob-<random>/`
/// in single-file mode, `git-difftool.<random>/` holding `left/` and `right/` in directory mode.
fn git_copy(dir: &Path, below: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(below);
    std::fs::create_dir_all(path.parent().expect("a directory")).expect("directories");
    std::fs::write(&path, bytes).expect("the copy is written");
    path
}

const NOT_READ_ONLY: [bool; 2] = [false, false];
const READ_ONLY_LEFT: [bool; 2] = [true, false];
const JJ_COPY: Access = Access::Temporary(Tool::Jj);
const GIT_COPY: Access = Access::Temporary(Tool::Git);

/// The text a [`ToolSide::File`] holds, its path and its access; none for an absent side.
fn file(side: &ToolSide) -> Option<(&str, &Path, Access)> {
    match side {
        ToolSide::File { path, text, access } => Some((text.content(), path, *access)),
        ToolSide::Absent { .. } => None,
    }
}

fn pair(paths: [PathBuf; 2], readonly: [bool; 2]) -> ToolPair {
    ToolPair { paths, absent: [None, None], readonly }
}

fn side_save(path: PathBuf, text: &str) -> SideSave {
    SideSave { path, encoding: Encoding::Utf8, text: Rope::from_str(text), expected: Vec::new() }
}

#[test]
fn a_pair_outside_every_temporary_directory_opens_as_given() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let [left, right] = [("left.txt", PARENT), ("right.txt", WORKING)].map(|(name, bytes)| {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).expect("written");
        path
    });
    let mut repo = RunRepository::none();
    let [l, r] =
        read_pair(&pair([left.clone(), right.clone()], [true, false]), &mut repo, dir.path())
            .expect("both sides read");
    assert_eq!(file(&l), Some(("a\nb\n", left.as_path(), Access::ReadOnly)));
    assert_eq!(file(&r), Some(("a\nB\n", right.as_path(), Access::Editable)));
}

/// jj's copies in a git repository: no working-copy file stands in for the right copy, so
/// both open read-only.
#[test]
fn jj_copies_in_a_git_repository_open_read_only() {
    let fixture = vcs_git::testing::Fixture::new();
    fixture.commit("one", &[(PATH, WORKING)]);
    fixture.write(PATH, WORKING);
    let (_dir, [left, right]) = jj_diff_copies(PATH, [PARENT, WORKING]);
    let root = fixture.root().as_std_path();
    let mut repo = RunRepository::find([root]);
    let [l, r] = read_pair(&pair([left.clone(), right.clone()], NOT_READ_ONLY), &mut repo, root)
        .expect("both sides read");
    assert_eq!(file(&l), Some(("a\nb\n", left.as_path(), JJ_COPY)));
    assert_eq!(file(&r), Some(("a\nB\n", right.as_path(), JJ_COPY)));
}

/// jj's default `diff-do-chdir` runs the tool in its temporary directory, with paths
/// relative to it.
#[test]
fn a_relative_jj_copy_opens_read_only() {
    let (dir, [left, _]) = jj_diff_copies(PATH, [PARENT, WORKING]);
    let cwd = left.parent().expect("jj's left directory").to_owned();
    // nextest runs each test in a process of its own.
    std::env::set_current_dir(&cwd).expect("the directory is entered");
    let paths = [PathBuf::from(PATH), PathBuf::from("../right").join(PATH)];
    let [l, r] = read_pair(&pair(paths, NOT_READ_ONLY), &mut RunRepository::none(), &cwd)
        .expect("both sides read");
    assert_eq!(file(&l).map(|(text, _, access)| (text, access)), Some(("a\nb\n", JJ_COPY)));
    assert_eq!(file(&r).map(|(text, _, access)| (text, access)), Some(("a\nB\n", JJ_COPY)));
    drop(dir);
}

/// `git difftool A B`, and `-R`: git passes a `git-blob-<random>` copy for each side that is
/// not the working-tree file, and deletes it after the run.
#[test]
fn a_git_blob_copy_on_the_right_opens_read_only() {
    let fixture = vcs_git::testing::Fixture::new();
    fixture.commit("one", &[(PATH, PARENT)]);
    let tmp = tempfile::tempdir().expect("a temporary directory");
    let left = git_copy(tmp.path(), "git-blob-qCaFyX/a.txt", PARENT);
    let right = git_copy(tmp.path(), "git-blob-kqiyva/a.txt", WORKING);
    let root = fixture.root().as_std_path();
    let mut repo = RunRepository::find([root]);
    let [l, r] = read_pair(&pair([left.clone(), right.clone()], READ_ONLY_LEFT), &mut repo, root)
        .expect("both sides read");
    assert_eq!(file(&l), Some(("a\nb\n", left.as_path(), Access::ReadOnly)), "--readonly-left");
    assert_eq!(file(&r), Some(("a\nB\n", right.as_path(), GIT_COPY)));
}

#[test]
fn a_copy_the_caller_made_read_only_is_read_only_not_temporary() {
    let tmp = tempfile::tempdir().expect("a temporary directory");
    let left = git_copy(tmp.path(), "git-blob-qCaFyX/a.txt", PARENT);
    let right = git_copy(tmp.path(), "git-blob-kqiyva/a.txt", WORKING);
    let [l, r] =
        read_pair(&pair([left, right], [true, true]), &mut RunRepository::none(), tmp.path())
            .expect("both sides read");
    assert_eq!(file(&l).map(|(_, _, access)| access), Some(Access::ReadOnly));
    assert_eq!(file(&r).map(|(_, _, access)| access), Some(Access::ReadOnly));
}

#[test]
fn names_like_gits_temporary_directories_are_not_copies() {
    let tmp = tempfile::tempdir().expect("a temporary directory");
    for below in [
        "git-blob-/a.txt",
        "my-git-blob-qCaFyX/a.txt",
        "git-difftool./right/a.txt",
        "git-difftool.SnjGzp/a.txt",
        "git-difftool.SnjGzp/right_state/a.txt",
    ] {
        let path = git_copy(tmp.path(), below, WORKING);
        let [_, r] = read_pair(
            &pair([path.clone(), path], READ_ONLY_LEFT),
            &mut RunRepository::none(),
            tmp.path(),
        )
        .expect("both sides read");
        assert_eq!(file(&r).map(|(_, _, access)| access), Some(Access::Editable), "{below}");
    }
}

/// `git difftool -d A B`: a right file that differs from the working tree is a copy git
/// deletes.
#[test]
fn a_git_dir_copy_of_another_commit_opens_read_only() {
    let fixture = vcs_git::testing::Fixture::new();
    fixture.commit("one", &[(NESTED, PARENT)]);
    fixture.write(NESTED, PARENT);
    let tmp = tempfile::tempdir().expect("a temporary directory");
    let left = git_copy(tmp.path(), "git-difftool.SnjGzp/left/src/a.txt", PARENT);
    let right = git_copy(tmp.path(), "git-difftool.SnjGzp/right/src/a.txt", WORKING);
    let root = fixture.root().as_std_path();
    let mut repo = RunRepository::find([root]);
    let [_, r] = read_pair(&pair([left, right.clone()], READ_ONLY_LEFT), &mut repo, root)
        .expect("both sides read");
    assert_eq!(file(&r), Some(("a\nB\n", right.as_path(), GIT_COPY)));
}

/// `git difftool -d --no-symlinks` copies a right file that matches the working tree, and
/// copies it back after the run, so saved edits persist.
#[test]
fn a_git_dir_copy_matching_the_working_tree_stays_editable() {
    let fixture = vcs_git::testing::Fixture::new();
    fixture.commit("one", &[(NESTED, PARENT)]);
    fixture.write(NESTED, WORKING);
    let tmp = tempfile::tempdir().expect("a temporary directory");
    let left = git_copy(tmp.path(), "git-difftool.SnjGzp/left/src/a.txt", PARENT);
    let right = git_copy(tmp.path(), "git-difftool.SnjGzp/right/src/a.txt", WORKING);
    let root = fixture.root().as_std_path();
    let mut repo = RunRepository::find([root]);
    let [_, r] = read_pair(&pair([left, right.clone()], READ_ONLY_LEFT), &mut repo, root)
        .expect("both sides read");
    assert_eq!(file(&r), Some(("a\nB\n", right.as_path(), Access::Editable)));
}

/// `git difftool -d` links a right file that matches the working tree to it.
#[cfg(unix)]
#[test]
fn a_git_dir_link_to_the_working_tree_stays_editable() {
    let fixture = vcs_git::testing::Fixture::new();
    fixture.commit("one", &[(PATH, PARENT)]);
    let target = fixture.write(PATH, WORKING);
    let tmp = tempfile::tempdir().expect("a temporary directory");
    let left = git_copy(tmp.path(), "git-difftool.SnjGzp/left/a.txt", PARENT);
    let right = tmp.path().join("git-difftool.SnjGzp/right/a.txt");
    std::fs::create_dir_all(right.parent().expect("a directory")).expect("directories");
    std::os::unix::fs::symlink(target.as_std_path(), &right).expect("the link is made");
    let root = fixture.root().as_std_path();
    let mut repo = RunRepository::find([root]);
    let [_, r] = read_pair(&pair([left, right.clone()], READ_ONLY_LEFT), &mut repo, root)
        .expect("both sides read");
    assert_eq!(file(&r), Some(("a\nB\n", right.as_path(), Access::Editable)));
}

/// Outside a repository nothing shows that git keeps the copy.
#[test]
fn a_git_dir_copy_outside_a_repository_opens_read_only() {
    let tmp = tempfile::tempdir().expect("a temporary directory");
    let left = git_copy(tmp.path(), "git-difftool.SnjGzp/left/a.txt", PARENT);
    let right = git_copy(tmp.path(), "git-difftool.SnjGzp/right/a.txt", WORKING);
    let [_, r] =
        read_pair(&pair([left, right], READ_ONLY_LEFT), &mut RunRepository::none(), tmp.path())
            .expect("both sides read");
    assert_eq!(file(&r).map(|(_, _, access)| access), Some(GIT_COPY));
}

#[test]
fn an_absent_side_opens_empty_and_titled() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let right = dir.path().join(PATH);
    std::fs::write(&right, WORKING).expect("written");
    let missing = dir.path().join("missing.txt");
    let pair = ToolPair {
        paths: [missing, right.clone()],
        absent: [Some("no file".to_owned()), None],
        readonly: NOT_READ_ONLY,
    };
    let [l, r] =
        read_pair(&pair, &mut RunRepository::none(), dir.path()).expect("the right side reads");
    match l {
        ToolSide::Absent { title, text } => {
            assert_eq!((title.as_str(), text.content()), ("no file", ""));
        }
        ToolSide::File { path, .. } => panic!("the absent side, got {}", path.display()),
    }
    assert_eq!(file(&r), Some(("a\nB\n", right.as_path(), Access::Editable)));
}

#[test]
fn an_unreadable_side_names_its_file() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let missing = dir.path().join("missing.txt");
    let pair = pair([missing.clone(), missing.clone()], NOT_READ_ONLY);
    let error = read_pair(&pair, &mut RunRepository::none(), dir.path()).unwrap_err();
    assert!(matches!(&error, SessionError::Read { path, .. } if *path == missing), "{error:?}");
}

/// A side read before the load, such as a pipe that gives its bytes once, opens from those
/// bytes. The load never opens its path again.
#[test]
fn a_side_read_before_the_load_opens_from_its_bytes() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let gone = dir.path().join("pipe");
    let right = dir.path().join(PATH);
    std::fs::write(&right, WORKING).expect("written");
    let read = [Some(PARENT.to_vec()), None];
    let [l, r] = read_pair_from(
        &pair([gone.clone(), right.clone()], NOT_READ_ONLY),
        read,
        &mut RunRepository::none(),
        dir.path(),
    )
    .expect("both sides read");
    assert_eq!(file(&l), Some(("a\nb\n", gone.as_path(), Access::Editable)));
    assert_eq!(file(&r), Some(("a\nB\n", right.as_path(), Access::Editable)));
}

/// Bytes read before the load decode as a file's bytes do: a decode error names the side.
#[test]
fn a_side_read_before_the_load_that_does_not_decode_names_its_file() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let left = dir.path().join("left.txt");
    // A UTF-8 BOM, then a byte that is no UTF-8.
    let read = [Some(b"\xef\xbb\xbfa\xff\n".to_vec()), Some(WORKING.to_vec())];
    let error = read_pair_from(
        &pair([left.clone(), dir.path().join("right.txt")], NOT_READ_ONLY),
        read,
        &mut RunRepository::none(),
        dir.path(),
    )
    .unwrap_err();
    assert!(matches!(&error, SessionError::Decode { path, .. } if *path == left), "{error:?}");
}

#[test]
fn a_save_writes_each_side_and_snapshots_nothing_outside_jj() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let [a, b] = ["a.txt", "b.txt"].map(|name| dir.path().join(name));
    let saved = save(&[side_save(a.clone(), "one\n"), side_save(b.clone(), "two\n")], None);
    assert!(saved.written.iter().all(Result::is_ok), "{:?}", saved.written);
    assert!(saved.snapshot.is_none());
    assert_eq!(std::fs::read(&a).expect("a"), b"one\n");
    assert_eq!(std::fs::read(&b).expect("b"), b"two\n");
}

#[test]
fn a_failed_write_leaves_the_other_side_written() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let into_a_directory = dir.path().to_owned();
    let b = dir.path().join("b.txt");
    let saved = save(&[side_save(into_a_directory, "one\n"), side_save(b.clone(), "two\n")], None);
    assert!(saved.written[0].is_err(), "a directory is not written over");
    assert!(saved.written[1].is_ok(), "{:?}", saved.written[1]);
    assert_eq!(std::fs::read(&b).expect("b"), b"two\n");
}

#[test]
fn git_has_no_jj_working_copy() {
    let fixture = vcs_git::testing::Fixture::new();
    fixture.commit("one", &[(PATH, WORKING)]);
    fixture.write(PATH, WORKING);
    let (_dir, [_, right]) = jj_diff_copies(PATH, [PARENT, WORKING]);
    let repo = fixture.open();
    let found = jj_working_copy(
        &repo,
        &right,
        fixture.root().as_std_path(),
        merge_content::ByteLimit::DEFAULT,
    )
    .expect("read");
    assert_eq!(found, None);
}

/// Tests that build a jj repository. `script/pre-commit` leaves them out (`.config/nextest.toml`).
mod jj_repo {
    use super::*;
    use vcs_jj::testing::Fixture;

    /// A repository whose `@` holds `WORKING` at `path` on a parent holding `PARENT`, with
    /// the working-copy file on disk as `@` holds it.
    fn working(path: &str) -> Fixture {
        let fixture = Fixture::new();
        let one = fixture.commit("one", &[(path, PARENT)]);
        let two = fixture.commit_on(&[&one], "two", &[(path, WORKING)]);
        fixture.edit(&two);
        fixture.write(path, WORKING);
        fixture
    }

    fn found(fixture: &Fixture, right: &Path, cwd: &Path) -> Option<PathBuf> {
        let repo = fixture.open();
        assert_eq!(repo.kind(), vcs::RepoKind::Jj);
        jj_working_copy(&repo, right, cwd, merge_content::ByteLimit::DEFAULT)
            .expect("the repository reads")
    }

    #[test]
    fn a_right_copy_of_the_working_copy_names_its_file() {
        let fixture = working(PATH);
        let (_dir, [_, right]) = jj_diff_copies(PATH, [PARENT, WORKING]);
        let root = canonical(fixture.root().as_std_path());
        assert_eq!(found(&fixture, &right, &root), Some(root.join(PATH)));
    }

    #[test]
    fn a_nested_path_from_a_subdirectory_names_the_file_under_the_root() {
        let fixture = working(NESTED);
        let (_dir, [_, right]) = jj_diff_copies(NESTED, [PARENT, WORKING]);
        let root = canonical(fixture.root().as_std_path());
        let cwd = root.join("src");
        assert_eq!(found(&fixture, &right, &cwd), Some(root.join("src").join("a.txt")));
    }

    #[test]
    fn a_relative_right_copy_resolves_against_the_working_directory() {
        let fixture = working(PATH);
        let (dir, _) = jj_diff_copies(PATH, [PARENT, WORKING]);
        let root = canonical(fixture.root().as_std_path());
        let relative = Path::new("right").join(PATH);
        let repo = fixture.open();
        // The tool runs in jj's directory: the repository came from elsewhere.
        assert_eq!(
            jj_working_copy(&repo, &relative, dir.path(), merge_content::ByteLimit::DEFAULT)
                .expect("read"),
            Some(root.join(PATH))
        );
    }

    #[test]
    fn a_left_copy_is_never_the_working_copy() {
        let fixture = working(PATH);
        // `jj diff --from @ --to @-` puts the working copy's bytes on the left.
        let (_dir, [left, _]) = jj_diff_copies(PATH, [WORKING, PARENT]);
        let root = canonical(fixture.root().as_std_path());
        assert_eq!(found(&fixture, &left, &root), None);
    }

    #[test]
    fn a_right_copy_of_another_revision_is_not_the_working_copy() {
        let fixture = working(PATH);
        // `jj diff -r @-`: the right side holds the parent's bytes.
        let (_dir, [_, right]) = jj_diff_copies(PATH, [b"", PARENT]);
        let root = canonical(fixture.root().as_std_path());
        assert_eq!(found(&fixture, &right, &root), None);
    }

    #[test]
    fn a_copy_matching_the_disk_but_not_the_working_copy_commit_is_not_it() {
        let fixture = working(PATH);
        // Edited back to the parent's bytes after the snapshot, then `jj diff -r @-`.
        fixture.write(PATH, PARENT);
        let (_dir, [_, right]) = jj_diff_copies(PATH, [b"", PARENT]);
        let root = canonical(fixture.root().as_std_path());
        assert_eq!(found(&fixture, &right, &root), None);
    }

    #[test]
    fn a_file_changed_on_disk_since_the_snapshot_is_not_overwritten() {
        let fixture = working(PATH);
        fixture.write(PATH, EDITED);
        let (_dir, [_, right]) = jj_diff_copies(PATH, [PARENT, WORKING]);
        let root = canonical(fixture.root().as_std_path());
        assert_eq!(found(&fixture, &right, &root), None);
    }

    #[test]
    fn a_file_missing_from_disk_is_not_the_working_copy() {
        let fixture = working(PATH);
        std::fs::remove_file(fixture.root().join(PATH)).expect("removed");
        let (_dir, [_, right]) = jj_diff_copies(PATH, [PARENT, WORKING]);
        let root = canonical(fixture.root().as_std_path());
        assert_eq!(found(&fixture, &right, &root), None);
    }

    #[test]
    fn a_path_outside_jjs_directory_is_not_a_copy() {
        let fixture = working(PATH);
        let elsewhere = tempfile::tempdir().expect("a temporary directory");
        let right = elsewhere.path().join("right").join(PATH);
        std::fs::create_dir_all(right.parent().expect("a directory")).expect("directories");
        std::fs::write(&right, WORKING).expect("written");
        let root = canonical(fixture.root().as_std_path());
        assert_eq!(found(&fixture, &right, &root), None);
    }

    #[test]
    fn a_right_copy_of_the_working_copy_opens_the_file_and_locks_the_left() {
        let fixture = working(PATH);
        let (_dir, [left, right]) = jj_diff_copies(PATH, [PARENT, WORKING]);
        let root = canonical(fixture.root().as_std_path());
        let mut repo = RunRepository::find([root.as_path()]);
        let [l, r] = read_pair(&pair([left.clone(), right], NOT_READ_ONLY), &mut repo, &root)
            .expect("both sides read");
        assert_eq!(
            file(&l),
            Some(("a\nb\n", left.as_path(), Access::ReadOnly)),
            "jj drops edits to its copy"
        );
        assert_eq!(file(&r), Some(("a\nB\n", root.join(PATH).as_path(), Access::Editable)));
    }

    #[test]
    fn a_read_only_right_copy_stays_jj_s_copy() {
        let fixture = working(PATH);
        let (_dir, [left, right]) = jj_diff_copies(PATH, [PARENT, WORKING]);
        let root = canonical(fixture.root().as_std_path());
        let mut repo = RunRepository::find([root.as_path()]);
        let [l, r] =
            read_pair(&pair([left.clone(), right.clone()], [false, true]), &mut repo, &root)
                .expect("both sides read");
        assert_eq!(file(&l), Some(("a\nb\n", left.as_path(), JJ_COPY)));
        assert_eq!(file(&r), Some(("a\nB\n", right.as_path(), Access::ReadOnly)));
    }

    /// `jj diff --tool -r @-`: neither copy is the working copy, and jj deletes both.
    #[test]
    fn copies_of_another_revision_open_read_only() {
        let fixture = working(PATH);
        let (_dir, [left, right]) = jj_diff_copies(PATH, [b"a\n", PARENT]);
        let root = canonical(fixture.root().as_std_path());
        let mut repo = RunRepository::find([root.as_path()]);
        let [l, r] =
            read_pair(&pair([left.clone(), right.clone()], NOT_READ_ONLY), &mut repo, &root)
                .expect("both sides read");
        assert_eq!(file(&l), Some(("a\n", left.as_path(), JJ_COPY)));
        assert_eq!(file(&r), Some(("a\nb\n", right.as_path(), JJ_COPY)));
    }

    #[test]
    fn a_save_in_jj_snapshots_the_working_copy() {
        let fixture = working(PATH);
        fixture.check_out_to_disk();
        let root = canonical(fixture.root().as_std_path());
        let repo = RunRepository::find([root.as_path()]);
        let working_copy = repo.working_copy().expect("a jj working copy");
        let held = FileText::from_rope(Rope::from_str("a\nB\n"), Encoding::Utf8);
        let side = SideSave { expected: vec![held], ..side_save(root.join(PATH), "a\nB\nc\n") };
        let saved = save(&[side], Some(&working_copy));
        assert!(saved.written[0].is_ok(), "{:?}", saved.written[0]);
        assert!(matches!(saved.snapshot, Some(Ok(()))), "{:?}", saved.snapshot);
        let open = fixture.open();
        let at = open.working_copy_id().expect("read").expect("a working copy");
        let held = open
            .file_at(camino::Utf8Path::new(PATH), &vcs::RevSpec::Commit(at))
            .expect("read")
            .expect("the file");
        assert_eq!(held, EDITED, "@ holds the save");
    }

    #[test]
    fn a_save_with_no_write_takes_no_snapshot() {
        let fixture = working(PATH);
        let root = canonical(fixture.root().as_std_path());
        let repo = RunRepository::find([root.as_path()]);
        let working_copy = repo.working_copy().expect("a jj working copy");
        let ops = fixture.operation_ids().len();
        let saved = save(&[side_save(root.clone(), "x\n")], Some(&working_copy));
        assert!(saved.written[0].is_err(), "a directory is not written over");
        assert!(saved.snapshot.is_none());
        assert_eq!(fixture.operation_ids().len(), ops, "no operation");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_on_disk_is_not_written_through() {
        let fixture = working(PATH);
        let root = canonical(fixture.root().as_std_path());
        let target = root.join("target.txt");
        std::fs::write(&target, WORKING).expect("written");
        std::fs::remove_file(root.join(PATH)).expect("removed");
        std::os::unix::fs::symlink(&target, root.join(PATH)).expect("linked");
        let (_dir, [_, right]) = jj_diff_copies(PATH, [PARENT, WORKING]);
        assert_eq!(found(&fixture, &right, &root), None);
    }
}
