//! `diff PATH` inputs from git and jj repositories built through gix and jj-lib (spec §6.1,
//! DESIGN.md §A7.1).

use std::path::Path;

use merge_core::text::DecodeError;
use merge_session::dir_diff::{Change, Content};
use merge_session::native::{self, LeftAt, NativeDiff, NativeError, Revision};
use merge_session::repository::RunRepository;
use vcs::VcsError;
use vcs_git::testing::Fixture;

fn load(path: &camino::Utf8Path, rev: Option<&str>) -> NativeDiff {
    try_load(path.as_std_path(), rev).expect("the inputs load")
}

/// [`native::load`] in the repository holding `path`, as `diff PATH` finds it.
fn try_load(path: &std::path::Path, rev: Option<&str>) -> Result<NativeDiff, NativeError> {
    native::load(&mut RunRepository::of_file(path), path, rev)
}

/// [`native::changed_files`] from the working directory `dir`, as path, change and content.
fn listed(dir: &camino::Utf8Path, rev: Option<&str>) -> (String, Vec<(String, Change, Content)>) {
    let listing = try_list(dir, rev).expect("the files are listed");
    let files = listing
        .files
        .iter()
        .map(|file| (file.display_path(), file.change.clone(), file.content))
        .collect();
    (listing.against.rev, files)
}

fn try_list(dir: &camino::Utf8Path, rev: Option<&str>) -> Result<native::Listing, NativeError> {
    let mut repo = RunRepository::find([dir.as_std_path()]);
    native::changed_files(&mut repo, rev)
}

fn file(path: &str, change: Change, content: Content) -> (String, Change, Content) {
    (path.to_owned(), change, content)
}

#[test]
fn a_revision_past_the_line_limit_is_refused() {
    let fixture = Fixture::new();
    let long = vec![b'\n'; merge_content::ByteLimit::DEFAULT.max_lines() + 1];
    fixture.commit("one", &[("a.txt", &long)]);
    fixture.write("a.txt", b"a\n");
    let error =
        try_load(fixture.root().join("a.txt").as_std_path(), Some("HEAD")).expect_err("too long");
    assert!(
        matches!(&error, NativeError::Decode {
            path,
            source: DecodeError::TooManyLines { lines: 8_388_609, limit: 8_388_608 },
            ..
        } if path == "a.txt"),
        "{error:?}"
    );
}

#[test]
fn the_working_tree_lists_its_staged_and_unstaged_changes_against_head() {
    let fixture = Fixture::new();
    let committed: &[(&str, &[u8])] = &[
        ("a.txt", b"1\n"),
        ("gone.txt", b"g\n"),
        ("same.txt", b"s\n"),
        ("undone.txt", b"u\n"),
        ("img.bin", b"\x00a"),
    ];
    fixture.commit("one", committed);
    // A staged change undone on disk, and a staged new file.
    fixture.stage(&[
        ("a.txt", b"1\n"),
        ("gone.txt", b"g\n"),
        ("same.txt", b"s\n"),
        ("undone.txt", b"staged\n"),
        ("img.bin", b"\x00a"),
        ("new.txt", b"n\n"),
    ]);
    for (path, bytes) in [
        ("a.txt", &b"2\n"[..]),
        ("same.txt", b"s\n"),
        ("undone.txt", b"u\n"),
        ("img.bin", b"\x00b"),
        ("new.txt", b"n\n"),
        ("untracked.txt", b"x\n"),
    ] {
        fixture.write(path, bytes);
    }
    assert_eq!(
        listed(fixture.root(), None),
        (
            "HEAD".to_owned(),
            vec![
                file("a.txt", Change::Modified, Content::Text),
                file("gone.txt", Change::Deleted, Content::Text),
                file("img.bin", Change::Modified, Content::Binary),
                file("new.txt", Change::Added, Content::Text),
            ]
        )
    );
}

#[test]
fn rev_lists_the_changes_against_that_revision() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"1\n")]);
    fixture.commit("two", &[("a.txt", b"2\n"), ("b.txt", b"b\n")]);
    fixture.stage(&[("a.txt", b"2\n"), ("b.txt", b"b\n")]);
    fixture.write("a.txt", b"2\n");
    fixture.write("b.txt", b"b\n");
    assert_eq!(listed(fixture.root(), Some("HEAD")), ("HEAD".to_owned(), vec![]));
    assert_eq!(
        listed(fixture.root(), Some("HEAD~1")),
        (
            "HEAD~1".to_owned(),
            vec![
                file("a.txt", Change::Modified, Content::Text),
                file("b.txt", Change::Added, Content::Text),
            ]
        )
    );
}

#[test]
fn a_listing_names_an_unknown_revision() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"1\n")]);
    let error = try_list(fixture.root(), Some("nope")).expect_err("no such revision");
    assert!(
        matches!(&error, NativeError::Vcs(VcsError::UnknownRevision(rev)) if rev == "nope"),
        "{error:?}"
    );
}

#[test]
fn a_listing_outside_any_repository_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir = camino::Utf8Path::from_path(dir.path()).expect("UTF-8");
    let error = try_list(dir, None).expect_err("no repository");
    assert!(matches!(&error, NativeError::Vcs(VcsError::NotARepository(_))), "{error:?}");
}

/// [`native::load_listed`] of `left` against `right`, from `listing`.
fn load_from(listing: &native::Listing, left: &str, right: &str) -> NativeDiff {
    let mut repo = RunRepository::find([listing.against.root.as_path()]);
    native::load_listed(&mut repo, &listing.against, Path::new(left), Path::new(right))
        .expect("loaded")
}

#[test]
fn a_listed_file_loads_from_the_commit_listed_though_head_moved() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"one\n"), ("old.txt", b"1\n2\n3\n4\n")]);
    fixture.stage(&[("a.txt", b"one\n"), ("new.txt", b"1\n2\n3\n4\n")]);
    fixture.write("a.txt", b"edited\n");
    fixture.write("new.txt", b"1\n2\n3\n4\n");
    let listing = try_list(fixture.root(), None).expect("listed");
    // A commit moves `HEAD` after the listing.
    fixture.commit("two", &[("a.txt", b"two\n"), ("new.txt", b"1\n2\n3\n4\n")]);
    let diff = load_from(&listing, "a.txt", "a.txt");
    assert_eq!((diff.left.content(), diff.left_at.clone()), ("one\n", named("HEAD")));
    let diff = load_from(&listing, "old.txt", "new.txt");
    assert_eq!((diff.left.content(), diff.left_at.clone()), ("1\n2\n3\n4\n", named("HEAD")));
}

const PNG_OLD: &[u8] = b"\x89PNG\r\n\x1a\n\0old";
const PNG_NEW: &[u8] = b"\x89PNG\r\n\x1a\n\0new";

#[test]
fn an_image_lists_as_an_image_and_its_listed_bytes_are_the_commit_s() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.png", PNG_OLD), ("as-text.png", PNG_OLD)]);
    fixture.write("a.png", PNG_NEW);
    fixture.write("as-text.png", b"text\n");
    let added: &[u8] = b"\x89PNG\r\n\x1a\n\0added";
    fixture.stage(&[("a.png", PNG_OLD), ("as-text.png", PNG_OLD), ("new.png", added)]);
    fixture.write("new.png", added);
    let listing = try_list(fixture.root(), None).expect("listed");
    let files: Vec<_> =
        listing.files.iter().map(|f| (f.display_path(), f.change.clone(), f.content)).collect();
    assert_eq!(
        files,
        [
            file("a.png", Change::Modified, Content::Image),
            file("as-text.png", Change::Modified, Content::Binary),
            file("new.png", Change::Added, Content::Image),
        ]
    );
    // A commit moves `HEAD` after the listing.
    fixture.commit("two", &[("a.png", PNG_NEW)]);
    let mut repo = RunRepository::find([listing.against.root.as_path()]);
    let mut bytes = |path: &str| native::listed_bytes(&mut repo, &listing.against, Path::new(path));
    assert_eq!(bytes("a.png").expect("read"), Some(PNG_OLD.to_vec()));
    assert_eq!(bytes("new.png").expect("read"), None);
}

#[cfg(unix)]
#[test]
fn a_symlink_deleted_retargeted_or_made_a_file_is_listed_as_special() {
    use std::os::unix::fs::symlink;
    use vcs::testing::Entry;
    let fixture = Fixture::new();
    let entries = [
        ("gone", Entry::Symlink("t")),
        ("moved", Entry::Symlink("t")),
        ("now-file", Entry::Symlink("t")),
        ("same", Entry::Symlink("t")),
        ("t", Entry::File(b"t\n")),
    ];
    fixture.commit_entries("one", &entries);
    fixture.stage_entries(&entries);
    let root = fixture.root().as_std_path();
    fixture.write("t", b"t\n");
    symlink("t", root.join("same")).expect("same");
    symlink("u", root.join("moved")).expect("moved");
    fixture.write("now-file", b"f\n");
    assert_eq!(
        listed(fixture.root(), None).1,
        [
            file("gone", Change::Deleted, Content::Special),
            file("moved", Change::Modified, Content::Special),
            file("now-file", Change::Modified, Content::Special),
        ]
    );
}

#[test]
fn a_submodule_moved_added_or_removed_is_listed_as_special() {
    use vcs::testing::Entry;
    let fixture = Fixture::new();
    let plain = Entry::File(b"f\n");
    fixture.commit_entries(
        "one",
        &[("f.txt", plain), ("gone", Entry::Submodule), ("moved", Entry::Submodule)],
    );
    // `git submodule update` after a move, `git submodule add`, `git rm`.
    fixture.stage_entries(&[
        ("added", Entry::Submodule),
        ("f.txt", plain),
        ("moved", Entry::SubmoduleMoved),
    ]);
    fixture.write("f.txt", b"f\n");
    fixture.write("added/inner.txt", b"i\n");
    fixture.write("moved/inner.txt", b"i\n");
    assert_eq!(
        listed(fixture.root(), None).1,
        [
            file("added", Change::Added, Content::Special),
            file("gone", Change::Deleted, Content::Special),
            file("moved", Change::Modified, Content::Special),
        ]
    );
}

#[test]
fn a_repository_without_commits_lists_its_files_as_added() {
    let fixture = Fixture::new();
    fixture.stage(&[("a.txt", b"1\n"), ("b.txt", b"b\n")]);
    fixture.write("a.txt", b"2\n");
    fixture.write("b.txt", b"b\n");
    fixture.write("untracked.txt", b"u\n");
    assert_eq!(
        listed(fixture.root(), None),
        (
            "HEAD".to_owned(),
            vec![
                file("a.txt", Change::Added, Content::Text),
                file("b.txt", Change::Added, Content::Text),
            ]
        )
    );
    let listing = try_list(fixture.root(), None).expect("listed");
    let diff = load_from(&listing, "a.txt", "a.txt");
    assert_eq!((diff.left.content(), diff.left_at.clone()), ("", absent("HEAD")));
    // A revision given by name must exist.
    let error = try_list(fixture.root(), Some("HEAD")).expect_err("no commit");
    assert!(
        matches!(&error, NativeError::Vcs(VcsError::UnknownRevision(rev)) if rev == "HEAD"),
        "{error:?}"
    );
}

#[test]
fn a_listed_file_loads_against_the_listing_s_revision() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("sub/a.txt", b"one\n"), ("gone.txt", b"g\n")]);
    fixture.commit("two", &[("sub/a.txt", b"two\n"), ("gone.txt", b"g\n")]);
    fixture.write("sub/a.txt", b"three\n");
    let listing = try_list(fixture.root(), Some("HEAD~1")).expect("listed");
    let diff = load_from(&listing, "sub/a.txt", "sub/a.txt");
    assert_eq!(diff.left.content(), "one\n");
    assert_eq!(diff.left_at, named("HEAD~1"));
    // The repository's root is canonical.
    let root = dunce::canonicalize(fixture.root()).expect("canonical");
    assert_eq!(listing.against.root, root);
    assert_eq!(diff.right, root.join("sub").join("a.txt"));
    // A file deleted on disk still loads its revision. The fixture commits without
    // writing files, so `gone.txt` is absent on disk.
    assert!(!root.join("gone.txt").exists());
    let diff = load_from(&listing, "gone.txt", "gone.txt");
    assert_eq!(diff.left.content(), "g\n");
    assert_eq!(diff.left_at, named("HEAD~1"));
    assert_eq!(load_from(&listing, "new.txt", "new.txt").left_at, absent("HEAD~1"));
    // A rename reads its old path at the revision and its new path on disk.
    let diff = load_from(&listing, "gone.txt", "sub/a.txt");
    assert_eq!(diff.left.content(), "g\n");
    assert_eq!(diff.right, root.join("sub").join("a.txt"));
}

#[test]
fn a_staged_rename_is_listed_at_its_new_path() {
    let fixture = Fixture::new();
    let body = b"1\n2\n3\n4\n";
    fixture.commit("one", &[("old.txt", body), ("keep.txt", b"k\n")]);
    // `git mv old.txt sub/new.txt`, then an edit that keeps 6 of 8 bytes.
    fixture.stage(&[("sub/new.txt", body), ("keep.txt", b"k\n")]);
    fixture.write("sub/new.txt", b"1\n2\n3\n5\n");
    fixture.write("keep.txt", b"k\n");
    let (_, files) = listed(fixture.root(), None);
    assert_eq!(
        files,
        [file("sub/new.txt", Change::Renamed { from: "old.txt".into() }, Content::Text)]
    );
}

#[test]
fn a_staged_copy_of_a_modified_file_is_listed_as_a_copy() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"1\n2\n3\n4\n")]);
    fixture.stage(&[("a.txt", b"1\n2\n3\n5\n"), ("sub/c.txt", b"1\n2\n3\n5\n")]);
    fixture.write("a.txt", b"1\n2\n3\n5\n");
    fixture.write("sub/c.txt", b"1\n2\n3\n5\n");
    let (_, files) = listed(fixture.root(), None);
    assert_eq!(
        files,
        [
            file("a.txt", Change::Modified, Content::Text),
            file("sub/c.txt", Change::Copied { from: "a.txt".into() }, Content::Text),
        ]
    );
    // A copy reads its source at the revision and its own path on disk.
    let listing = try_list(fixture.root(), None).expect("listed");
    let diff = load_from(&listing, "a.txt", "sub/c.txt");
    assert_eq!(diff.left.content(), "1\n2\n3\n4\n");
    assert_eq!(diff.right, listing.against.root.join("sub").join("c.txt"));
}

#[test]
fn an_untracked_copy_of_a_deleted_file_is_no_rename_in_git() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("old.txt", b"body\n")]);
    fixture.stage(&[]);
    fixture.write("new.txt", b"body\n");
    let (_, files) = listed(fixture.root(), None);
    assert_eq!(files, [file("old.txt", Change::Deleted, Content::Text)]);
}

#[test]
fn an_unstaged_file_is_compared_with_head_titled_by_branch() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("src/a.txt", b"committed\n")]);
    fixture.stage(&[("src/a.txt", b"committed\n")]);
    let path = fixture.write("src/a.txt", b"edited\n");
    let diff = load(&path, None);
    assert_eq!(diff.left.content(), "committed\n");
    assert_eq!(diff.left_at, named("main"));
    assert_eq!(diff.right, path.as_std_path());
}

#[test]
fn an_operation_needs_jj() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"committed\n")]);
    let path = fixture.write("a.txt", b"edited\n");
    let refused = native::load_at_operation(
        &mut RunRepository::of_file(path.as_std_path()),
        path.as_std_path(),
        "@",
    );
    assert!(matches!(refused, Err(NativeError::NeedsJj("diff --op"))), "{refused:?}");
}

#[test]
fn a_staged_file_is_compared_with_the_index() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"committed\n")]);
    fixture.stage(&[("a.txt", b"staged\n")]);
    let path = fixture.write("a.txt", b"edited\n");
    let diff = load(&path, None);
    assert_eq!(diff.left.content(), "staged\n");
    assert_eq!(diff.left_at, named("index"));
}

#[test]
fn rev_picks_the_revision_and_titles_the_pane() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"one\n")]);
    fixture.commit("two", &[("a.txt", b"two\n")]);
    fixture.stage(&[("a.txt", b"two\n")]);
    let path = fixture.write("a.txt", b"three\n");
    let diff = load(&path, Some("HEAD~1"));
    assert_eq!(diff.left.content(), "one\n");
    assert_eq!(diff.left_at, named("HEAD~1"));
}

/// [`native::load_last_change`] in the repository holding `path`.
fn last_change(path: &camino::Utf8Path) -> Result<(NativeDiff, vcs::RevSpec), NativeError> {
    let path = path.as_std_path();
    native::load_last_change(&mut RunRepository::of_file(path), path)
}

#[test]
fn last_change_compares_with_the_parent_of_the_commit_that_changed_the_file() {
    let fixture = Fixture::new();
    let one = fixture.commit("one", &[("a.txt", b"one\n")]).to_string();
    let two = fixture.commit("two", &[("a.txt", b"two\n")]).to_string();
    let files: &[(&str, &[u8])] = &[("a.txt", b"two\n"), ("b.txt", b"b\n")];
    fixture.commit("three", files);
    fixture.stage(files);
    let path = fixture.write("a.txt", b"edited\n");
    let (diff, rev) = last_change(&path).expect("the inputs load");
    assert_eq!(diff.left.content(), "one\n");
    assert_eq!(diff.left_at, named(&format!("{}^", &two[..7])));
    assert_eq!(diff.right, path.as_std_path());
    assert_eq!(rev, vcs::RevSpec::Commit(vcs::CommitId::new(one)));
}

#[test]
fn last_change_of_a_file_from_the_first_commit_compares_with_nothing() {
    let fixture = Fixture::new();
    let one = fixture.commit("one", &[("a.txt", b"one\n")]).to_string();
    let path = fixture.write("a.txt", b"one\n");
    let (diff, _) = last_change(&path).expect("the inputs load");
    assert_eq!(diff.left.content(), "");
    assert_eq!(diff.left_at, absent(&format!("{}^", &one[..7])));
}

#[test]
fn last_change_at_a_git_merge_compares_with_its_first_parent() {
    let fixture = Fixture::new();
    let one = fixture.commit("one", &[("a.txt", b"one\n")]);
    let left = fixture.commit("left", &[("a.txt", b"left\n")]);
    let right = fixture.commit_on(&[one], "right", &[("a.txt", b"one\n")]);
    fixture.merge(&[left, right], "merge", &[("a.txt", b"edited\n")]);
    let path = fixture.write("a.txt", b"edited\n");
    assert_eq!(last_change(&path).expect("the inputs load").0.left.content(), "left\n");
}

#[test]
fn last_change_of_a_file_no_commit_holds_is_refused() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"one\n")]);
    let path = fixture.write("src/new.txt", b"new\n");
    let error = last_change(&path).expect_err("no commit holds the file");
    let new = camino::Utf8Path::new("src").join("new.txt");
    assert_eq!(error.to_string(), format!("no commit before the working copy changed {new}"));
}

#[test]
fn last_change_on_parallel_branches_names_each_commit_and_a_revision_to_give() {
    let fixture = Fixture::new();
    let one = fixture.commit("one", &[("a.txt", b"1\n2\n3\n")]);
    let left = fixture.commit("fix left", &[("a.txt", b"L\n2\n3\n")]);
    let right = fixture.commit_on(&[one], "fix right", &[("a.txt", b"1\n2\nR\n")]);
    fixture.merge(&[left, right], "merge", &[("a.txt", b"L\n2\nR\n")]);
    let path = fixture.write("a.txt", b"L\n2\nR\n");
    let error = last_change(&path).expect_err("two commits last changed the file");
    let NativeError::ParallelChanges { path, mut changes, example } = error else {
        panic!("expected ParallelChanges, got {error:?}");
    };
    let [left, right] = [left, right].map(|id| id.to_string()[..7].to_owned());
    assert_eq!(path, "a.txt");
    assert!([format!("{left}^"), format!("{right}^")].contains(&example), "{example}");
    changes.sort();
    let mut expected = [format!("{left} fix left"), format!("{right} fix right")];
    expected.sort();
    assert_eq!(changes, expected);
}

#[test]
fn a_file_absent_from_the_parent_is_compared_with_nothing() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"a\n")]);
    fixture.stage(&[("a.txt", b"a\n")]);
    let path = fixture.write("new.txt", b"new\n");
    let diff = load(&path, None);
    assert_eq!(diff.left.content(), "");
    assert_eq!(diff.left_at, absent("main"));
}

#[test]
fn a_file_absent_from_a_given_revision_says_so_in_the_title() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"a\n")]);
    fixture.commit("two", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    fixture.stage(&[("b.txt", b"b\n")]);
    let path = fixture.write("b.txt", b"edited\n");
    let diff = load(&path, Some("HEAD~1"));
    assert_eq!(diff.left.content(), "");
    assert_eq!(diff.left_at, absent("HEAD~1"));
}

#[test]
fn an_empty_file_at_the_revision_keeps_the_plain_title() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"")]);
    fixture.stage(&[("a.txt", b"")]);
    let path = fixture.write("a.txt", b"edited\n");
    let diff = load(&path, None);
    assert_eq!(diff.left.content(), "");
    assert_eq!(diff.left_at, named("main"));
}

#[test]
fn a_path_given_through_a_parent_directory_resolves() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"committed\n")]);
    fixture.stage(&[("a.txt", b"committed\n")]);
    fixture.write("a.txt", b"edited\n");
    let indirect = fixture.write("src/b.txt", b"b\n").with_file_name("../a.txt");
    assert_eq!(load(&indirect, None).left.content(), "committed\n");
}

#[test]
fn a_file_outside_any_repository_is_named() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("a.txt");
    std::fs::write(&path, "a\n").expect("the file is written");
    match try_load(&path, None) {
        Err(NativeError::Vcs(VcsError::NotARepository(_))) => {}
        other => panic!("expected NotARepository, got {other:?}"),
    }
}

#[test]
fn a_missing_working_copy_file_is_named() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"a\n")]);
    let path = fixture.root().join("gone.txt");
    match try_load(path.as_std_path(), None) {
        Err(NativeError::Find { path: named, .. }) => assert_eq!(named, path.as_std_path()),
        other => panic!("expected Find, got {other:?}"),
    }
}

#[test]
fn an_unknown_revision_is_named() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"a\n")]);
    let path = fixture.write("a.txt", b"b\n");
    match try_load(path.as_std_path(), Some("nope")) {
        Err(NativeError::Vcs(VcsError::UnknownRevision(rev))) => assert_eq!(rev, "nope"),
        other => panic!("expected UnknownRevision, got {other:?}"),
    }
}

#[test]
fn a_binary_parent_is_refused_with_its_revision() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.bin", b"\0\x01\x02")]);
    fixture.stage(&[("a.bin", b"\0\x01\x02")]);
    let path = fixture.write("a.bin", b"text now\n");
    match try_load(path.as_std_path(), None) {
        Err(NativeError::Decode { path, rev, .. }) => {
            assert_eq!(path, "a.bin");
            assert_eq!(rev, "HEAD");
        }
        other => panic!("expected Decode, got {other:?}"),
    }
}

/// git takes the working tree in at `git add`, so a save in a git repository snapshots
/// nothing (spec §6.1).
#[test]
fn a_git_repository_has_no_working_copy_to_snapshot() {
    let fixture = Fixture::new();
    let path = fixture.write("a.txt", b"edited\n");
    assert!(RunRepository::of_file(path.as_std_path()).working_copy().is_none());
    assert!(RunRepository::none().working_copy().is_none());
}

/// The split window reads a file of git's listing from its snapshot of the files on disk and
/// from `HEAD`, as the listing read them; before the first commit, the left side is empty.
#[test]
fn a_file_of_a_split_in_git_loads_as_listed() {
    use merge_session::jj_native::{Placement, SplitRequest};
    let request = SplitRequest {
        rev: None,
        paths: &[],
        commits: &[],
        to: &[],
        lines: &[],
        placement: Placement::default(),
        apply: false,
        listed_at: None,
    };
    let content = |text: &merge_core::text::Text| text.content().to_owned();
    let fixture = Fixture::new();
    let root = fixture.root().as_std_path();
    let discovery = merge_session::repository::Discovery::default();
    fixture.write("a.txt", b"one\n");
    let listed = merge_session::jj_native::split(root, &[], &request, &discovery).expect("listed");
    let file =
        native::load_absorbed(&mut discovery.find([root]), &listed.source_id, "a.txt".into())
            .expect("the file loads");
    assert_eq!(
        (content(&file.parents), file.at.as_ref().map(content)),
        (String::new(), Some("one\n".to_owned()))
    );
    fixture.commit("one", &[("a.txt", b"one\n")]);
    fixture.write("a.txt", b"two\n");
    let listed = merge_session::jj_native::split(root, &[], &request, &discovery).expect("listed");
    fixture.write("a.txt", b"three\n");
    let file =
        native::load_absorbed(&mut discovery.find([root]), &listed.source_id, "a.txt".into())
            .expect("the file loads");
    assert_eq!(content(&file.parents), "one\n");
    assert_eq!(file.at.as_ref().map(content), Some("two\n".to_owned()));
}

mod jj_repo {
    use std::path::Path;

    use super::{
        Change, Content, LeftAt, NativeError, Revision, VcsError, absent, file, listed, load, named,
    };
    use merge_session::dir_diff::ChangedFile;
    use merge_session::jj_native;
    use merge_session::native::{self, VersionChange, VersionSide};
    use merge_session::repository::{Discovery, RunRepository};
    use vcs::{RepoKind, Repository as _};
    use vcs_jj::config::ConfigEnv;
    use vcs_jj::testing::{Committed, Fixture};

    #[test]
    fn a_file_is_compared_with_at_minus_titled_by_its_revision() {
        let fixture = Fixture::new();
        fixture.commit("fix parsing\n\nbody\n", &[("src/a.txt", b"committed\n")]);
        let path = fixture.write("src/a.txt", b"edited\n");
        let diff = load(&path, None);
        assert_eq!(diff.left.content(), "committed\n");
        // The heading's revision chip names the change (spec §5).
        assert_eq!(diff.left_at, named("@-"));
        assert_eq!(diff.right, path.as_std_path());
    }

    #[test]
    fn last_change_is_titled_by_the_change_and_skips_at() {
        let fixture = Fixture::new();
        let one = fixture.commit("one", &[("a.txt", b"one\n")]);
        let two = fixture.commit("two", &[("a.txt", b"two\n")]);
        fixture.commit("three", &[("a.txt", b"two\n"), ("b.txt", b"b\n")]);
        fixture.check_out_to_disk();
        let path = fixture.write("a.txt", b"edited\n");
        snapshot(&fixture, b"edited\n");
        let (diff, rev) = super::last_change(&path).expect("the inputs load");
        assert_eq!(diff.left.content(), "one\n");
        assert_eq!(diff.left_at, named(&format!("{}-", &two.change_id[..8])));
        assert_eq!(rev, vcs::RevSpec::Commit(vcs::CommitId::new(one.commit)));
    }

    /// More than the numbers that jj gives the copies of [`divergent_edits`], hidden ones
    /// included.
    const NUMBERS: usize = 4;

    /// Two copies of one change, each with its own edit of `a.txt` on one parent, and the
    /// name `CHANGE/N` that jj gives each copy.
    fn divergent_edits(fixture: &Fixture) -> [(Committed, String); 2] {
        let base = fixture.commit("base", &[("a.txt", b"1\n2\n3\n")]);
        let first = fixture.commit_on(&[&base], "first", &[("a.txt", b"L\n2\n3\n")]);
        let second = fixture.divergent_copy(&first, &[&base], "second");
        let second = fixture.amend(&second, &[("a.txt", b"1\n2\nR\n")]);
        let repo = fixture.open();
        [first, second].map(|copy| {
            let id = vcs::CommitId::new(copy.commit.clone());
            let name = (0..NUMBERS)
                .map(|number| format!("{}/{number}", &copy.change_id[..8]))
                .find(|name| repo.commits(name).is_ok_and(|named| named == [id.clone()]))
                .expect("a number for the copy");
            (copy, name)
        })
    }

    #[test]
    fn last_change_in_both_copies_of_a_change_names_each_copy_and_a_revision_to_give() {
        let fixture = Fixture::new();
        let [(first, first_name), (second, second_name)] = divergent_edits(&fixture);
        assert_ne!(first_name, second_name);
        fixture.check_out(&[&first, &second]);
        let path = fixture.write("a.txt", b"L\n2\nR\n");
        let error = super::last_change(&path).expect_err("both copies changed the file");
        let NativeError::ParallelChanges { mut changes, example, .. } = error else {
            panic!("expected ParallelChanges, got {error:?}");
        };
        changes.sort();
        let mut expected = [format!("{first_name} first"), format!("{second_name} second")];
        expected.sort();
        assert_eq!(changes, expected);
        assert!(
            [format!("{first_name}-"), format!("{second_name}-")].contains(&example),
            "{example}"
        );
        assert_eq!(load(&path, Some(&example)).left.content(), "1\n2\n3\n");
    }

    #[test]
    fn last_change_in_one_copy_of_a_change_is_titled_by_the_copy() {
        let fixture = Fixture::new();
        let [_, (second, name)] = divergent_edits(&fixture);
        fixture.check_out(&[&second]);
        let path = fixture.write("a.txt", b"1\n2\nR\n");
        let (diff, _) = super::last_change(&path).expect("the inputs load");
        assert_eq!(diff.left.content(), "1\n2\n3\n");
        assert_eq!(diff.left_at, named(&format!("{name}-")));
    }

    #[test]
    fn last_change_that_resolved_a_conflict_compares_with_the_conflict_in_parent_order() {
        let (fixture, markers) = conflicted_merge();
        let merge = fixture.working_copy_commit();
        let resolved = fixture.amend(&merge, &[("a.txt", b"resolved\n")]);
        fixture.check_out(&[&resolved]);
        let path = fixture.write("a.txt", b"resolved\n");
        let (diff, _) = super::last_change(&path).expect("the inputs load");
        assert_eq!(diff.left.content(), markers);
        assert!(matches!(&diff.conflict, Some(vcs::RevSpec::Merge(ids)) if ids.len() == 2));
    }

    #[test]
    fn a_file_absent_from_at_minus_says_so_in_the_title() {
        let fixture = Fixture::new();
        fixture.commit("one", &[("a.txt", b"a\n")]);
        let path = fixture.write("new.txt", b"new\n");
        let diff = load(&path, None);
        assert_eq!(diff.left.content(), "");
        assert_eq!(diff.left_at, absent("@-"));
    }

    /// Write `bytes` to `a.txt` and snapshot it; the new head operation's ID.
    fn snapshot(fixture: &Fixture, bytes: &[u8]) -> String {
        let path = fixture.write("a.txt", bytes);
        let mut repo = vcs_jj::JjRepository::discover(fixture.root()).expect("the repository");
        vcs::Repository::snapshot(&mut repo).expect("the snapshot");
        drop(path);
        fixture.operation_ids()[0].clone()
    }

    #[test]
    fn an_operation_compares_with_the_working_copy_then() {
        let fixture = Fixture::new();
        let one = snapshot(&fixture, b"one\n");
        let commit_then = fixture.working_copy_id();
        snapshot(&fixture, b"two\n");
        let path = fixture.write("a.txt", b"three\n");
        let (diff, commit) = native::load_at_operation(
            &mut RunRepository::of_file(path.as_std_path()),
            path.as_std_path(),
            &one[..8],
        )
        .expect("the inputs load");
        assert_eq!(diff.left.content(), "one\n");
        assert_eq!(
            diff.left_at,
            LeftAt {
                revision: Revision::Operation(one[..vcs_jj::SHORT_ID].to_owned()),
                exists: true
            }
        );
        assert_eq!(commit.as_str(), commit_then);
    }

    #[test]
    fn an_operation_before_the_file_says_so_in_the_title() {
        let fixture = Fixture::new();
        let ids = fixture.operation_ids();
        let first = ids[ids.len() - 2].clone();
        let path = fixture.write("a.txt", b"new\n");
        let (diff, _) = native::load_at_operation(
            &mut RunRepository::of_file(path.as_std_path()),
            path.as_std_path(),
            &first,
        )
        .expect("the inputs load");
        assert_eq!(diff.left.content(), "");
        assert_eq!(
            diff.left_at,
            LeftAt {
                revision: Revision::Operation(first[..vcs_jj::SHORT_ID].to_owned()),
                exists: false
            }
        );
    }

    /// A version's text and its title.
    type Shown = (String, LeftAt);

    /// What each version of `a.txt` in `fixture` changed, newest first: before and after it.
    fn changes(fixture: &Fixture) -> Vec<(Option<Shown>, Shown)> {
        let discovery = Discovery::new(ConfigEnv::default());
        let root = fixture.root().as_std_path();
        let file = fixture.root().join("a.txt");
        let history =
            jj_native::file_history(root, file.as_std_path(), None, &discovery).expect("a history");
        let side = |side: VersionSide| (side.text.content().to_owned(), side.at);
        history
            .versions
            .iter()
            .map(|version| {
                let change = native::load_version(root, Path::new("a.txt"), version, &discovery);
                let VersionChange { before, after } = change.expect("the version loads");
                (before.map(side), side(after))
            })
            .collect()
    }

    fn at(operation: &str, exists: bool) -> LeftAt {
        let revision = Revision::Operation(operation[..vcs_jj::SHORT_ID].to_owned());
        LeftAt { revision, exists }
    }

    #[test]
    fn a_conflicted_version_loads_as_snapshot_markers_beside_the_version_that_resolved_it() {
        let fixture = Fixture::new();
        fixture.three_way("a.txt", [b"base\n", b"left\n", b"right\n"]);
        fixture.check_out_to_disk();
        snapshot(&fixture, b"resolved\n");
        let changes = changes(&fixture);
        let (Some((before, _)), (after, _)) = &changes[0] else {
            panic!("the resolution replaced a version, got {changes:?}");
        };
        // jj's `snapshot` style, whatever style wrote the file to disk.
        assert_eq!(
            vcs_jj::testing::without_conflict_labels(before),
            "<<<<<<<\n+++++++\nleft\n-------\nbase\n+++++++\nright\n>>>>>>>\n"
        );
        assert_eq!(after, "resolved\n");
    }

    #[test]
    fn a_version_loads_with_the_one_it_replaced_and_not_the_file_on_disk() {
        let fixture = Fixture::new();
        let one = snapshot(&fixture, b"one\n");
        let two = snapshot(&fixture, b"two\n");
        std::fs::remove_file(fixture.root().join("a.txt")).expect("a.txt is removed");
        let changes = changes(&fixture);
        let [gone, second, first, start] = &changes[..] else {
            panic!("four versions, got {changes:?}");
        };
        let (one, two) =
            (("one\n".to_owned(), at(&one, true)), ("two\n".to_owned(), at(&two, true)));
        assert_eq!(gone.0.as_ref(), Some(&two));
        assert_eq!((gone.1.0.as_str(), gone.1.1.exists), ("", false));
        assert_eq!(second, &(Some(one.clone()), two));
        assert_eq!(first, &(Some(start.1.clone()), one));
        assert_eq!(start.0, None, "the oldest version replaced none");
    }

    #[test]
    fn earlier_versions_that_differ_in_no_file_are_found() {
        let fixture = Fixture::new();
        let parent = fixture.commit_on(&[], "parent", &[("a.txt", b"1\n")]);
        let child = fixture.commit_on(&[&parent], "child", &[("a.txt", b"1\n"), ("b.txt", b"x\n")]);
        // Rebased: its own edit, b.txt, is the same.
        fixture.amend(&parent, &[("a.txt", b"0\n")]);
        let rebased = fixture.latest(&child);
        let edited = fixture.amend(&rebased, &[("a.txt", b"0\n"), ("b.txt", b"y\n")]);
        let described = fixture.describe_without_git_export(&edited, "edited");
        let id = |c: &vcs_jj::testing::Committed| vcs::CommitId::new(c.commit.clone());
        let found = native::unchanged_since(
            fixture.root().as_std_path(),
            &[id(&edited), id(&rebased), id(&child)],
            &id(&described),
            &Discovery::new(ConfigEnv::default()),
        )
        .expect("the versions compare");
        assert_eq!(found, [true, false, false]);
        let against_rebased = native::unchanged_since(
            fixture.root().as_std_path(),
            &[id(&child)],
            &id(&rebased),
            &Discovery::new(ConfigEnv::default()),
        )
        .expect("the versions compare");
        assert_eq!(against_rebased, [true], "a rebase alone changes nothing of the change's own");
    }

    #[test]
    fn a_conflicted_operation_compares_by_its_markers() {
        let fixture = Fixture::new();
        fixture.three_way("a.txt", [b"a\n", b"left\n", b"right\n"]);
        fixture.check_out_to_disk();
        let path = fixture.root().join("a.txt");
        let conflicted = fixture.operation_ids()[0].clone();
        let (diff, _) = native::load_at_operation(
            &mut RunRepository::of_file(path.as_std_path()),
            path.as_std_path(),
            &conflicted,
        )
        .expect("the inputs load");
        let on_disk = std::fs::read_to_string(&path).expect("a.txt reads");
        assert!(on_disk.starts_with("<<<<<<< "), "{on_disk}");
        assert_eq!(diff.left.content(), on_disk, "as jj writes the conflict to disk");
        assert_eq!(diff.left_at, at(&conflicted, true));
    }

    /// `one` writes `a.txt`; the working copy sits on it, checked out to disk.
    fn on_one() -> Fixture {
        let fixture = Fixture::new();
        fixture.commit("one", &[("a.txt", b"one\n")]);
        fixture.check_out_to_disk();
        fixture
    }

    /// `a.txt` in the `@` that `absorb` lists now, read after `then` runs.
    fn absorbed(
        fixture: &Fixture,
        then: impl FnOnce(),
    ) -> Result<native::AbsorbedFile, native::NativeError> {
        let root = fixture.root().as_std_path();
        let discovery = Discovery::default();
        let request = merge_session::jj_native::AbsorbRequest::default();
        let listed = merge_session::jj_native::absorb(root, &[], &request, &discovery)
            .expect("the hunks list");
        then();
        native::load_absorbed(&mut discovery.find([root]), &listed.at, "a.txt".into())
    }

    fn content(text: &merge_core::text::Text) -> &str {
        text.content()
    }

    #[test]
    fn an_absorbed_file_is_read_as_listed_after_the_working_copy_moves_on() {
        let fixture = on_one();
        fixture.write("a.txt", b"two\n");
        let file = absorbed(&fixture, || {
            snapshot(&fixture, b"three\n");
        })
        .expect("the file loads");
        assert_eq!(content(&file.parents), "one\n");
        assert_eq!(file.at.as_ref().map(content), Some("two\n"));
        let root = dunce::canonicalize(fixture.root()).expect("the root");
        assert_eq!(file.path, root.join("a.txt"));
        assert!(!file.current, "a new commit is the working copy's");
    }

    #[test]
    fn an_absorbed_file_that_at_deletes_has_no_text_there() {
        let fixture = on_one();
        std::fs::remove_file(fixture.root().join("a.txt")).expect("a.txt is removed");
        let file = absorbed(&fixture, || {}).expect("the file loads");
        assert_eq!(content(&file.parents), "one\n");
        assert!(file.at.is_none(), "{:?}", file.at);
        assert!(file.current, "nothing moved on");
    }

    #[test]
    fn an_absorbed_file_that_is_not_text_says_which_side() {
        let fixture = on_one();
        fixture.write("a.txt", b"\0\x01\x02\n");
        let error = absorbed(&fixture, || {}).expect_err("a binary file is refused");
        let commit = fixture.working_copy_id();
        assert!(
            matches!(&error, native::NativeError::Decode { path, rev, .. }
                if path == "a.txt" && *rev == commit),
            "{error:?}"
        );
    }

    #[test]
    fn rev_takes_a_revset() {
        let fixture = Fixture::new();
        fixture.commit("one", &[("a.txt", b"one\n")]);
        fixture.commit("two", &[("a.txt", b"two\n")]);
        let path = fixture.write("a.txt", b"three\n");
        let diff = load(&path, Some("@--"));
        assert_eq!(diff.left.content(), "one\n");
        assert_eq!(diff.left_at, named("@--"));
    }

    #[test]
    fn rev_takes_the_user_s_revset_aliases() {
        let fixture = Fixture::new();
        fixture.commit("one", &[("a.txt", b"one\n")]);
        fixture.commit("two", &[("a.txt", b"two\n")]);
        let path = fixture.write("a.txt", b"three\n");
        let dir = tempfile::tempdir().expect("a temporary directory");
        let config = dir.path().join("config.toml");
        std::fs::write(&config, "[revset-aliases]\n\"older()\" = \"@--\"\n")
            .expect("the config is written");
        let environment = std::collections::HashMap::from([(
            "JJ_CONFIG".to_owned(),
            config.to_str().expect("UTF-8").to_owned(),
        )]);
        let config = vcs_jj::config::ConfigEnv { environment, ..Default::default() };
        let mut run = Discovery::new(config).of_file(path.as_std_path());
        let diff = native::load(&mut run, path.as_std_path(), Some("older()"))
            .expect("the alias names a revision");
        assert_eq!(diff.left.content(), "one\n");
        assert_eq!(diff.left_at, named("older()"));
    }

    #[test]
    fn every_repository_of_a_run_reads_the_jj_config_its_env_names() {
        let fixture = Fixture::new();
        fixture.commit("one", &[("a.txt", b"one\n")]);
        fixture.commit("two", &[("a.txt", b"two\n")]);
        let path = fixture.write("a.txt", b"three\n");
        let dir = tempfile::tempdir().expect("a temporary directory");
        let config = dir.path().join("config.toml");
        std::fs::write(&config, "[revset-aliases]\n\"older()\" = \"@--\"\n")
            .expect("the config is written");
        let env = merge_session::env::Env {
            jj_config: Some(config.into_os_string()),
            ..merge_session::env::Env::default()
        };
        let discovery = Discovery::from_env(&env);
        let (root, file) = (fixture.root().as_std_path(), path.as_std_path());
        let runs = [
            ("find", discovery.find([root])),
            ("of_merge", discovery.of_merge(Some(root), None)),
            ("of_diff_tool", discovery.of_diff_tool(Some(root), file)),
            ("of_file", discovery.of_file(file)),
            ("of_resolve", discovery.of_resolve(root, None)),
        ];
        for (constructor, mut run) in runs {
            let diff = native::load(&mut run, file, Some("older()"))
                .unwrap_or_else(|e| panic!("{constructor}: the alias names a revision: {e}"));
            assert_eq!(diff.left.content(), "one\n", "{constructor}");
        }
        let mut handed_on = discovery.find([root]).discovery().find([root]);
        let diff = native::load(&mut handed_on, file, Some("older()")).expect("handed on");
        assert_eq!(diff.left.content(), "one\n", "a repository found from the run's discovery");
    }

    #[test]
    fn rev_takes_jj_s_default_trunk_alias() {
        // Without a remote bookmark, jj's `trunk()` is the root commit, which holds no file.
        let fixture = Fixture::new();
        fixture.commit("one", &[("a.txt", b"one\n")]);
        let path = fixture.write("a.txt", b"two\n");
        let mut run =
            Discovery::new(vcs_jj::config::ConfigEnv::default()).of_file(path.as_std_path());
        let diff = native::load(&mut run, path.as_std_path(), Some("trunk()"))
            .expect("jj's default alias names a revision");
        assert_eq!(diff.left.content(), "");
        assert_eq!(diff.left_at, absent("trunk()"));
    }

    #[test]
    fn a_merge_working_copy_is_titled_by_its_revision() {
        let fixture = Fixture::new();
        let left = fixture.commit_on(&[], "left", &[("a.txt", b"left\n")]);
        let right = fixture.commit_on(&[], "right", &[("b.txt", b"right\n")]);
        fixture.check_out(&[&left, &right]);
        let path = fixture.write("a.txt", b"edited\n");
        let diff = load(&path, None);
        assert_eq!(diff.left.content(), "left\n");
        assert_eq!(diff.left_at, named("@-"));
    }

    #[test]
    fn a_colocated_repository_is_read_as_jj_though_git_sees_it_too() {
        let fixture = Fixture::colocated();
        fixture.commit("one", &[("a.txt", b"committed\n")]);
        let path = fixture.write("a.txt", b"edited\n");
        let repo = native::discover(fixture.root()).expect("the repository is found");
        assert_eq!(repo.kind(), RepoKind::Jj);
        let diff = load(&path, None);
        assert_eq!(diff.left_at, named("@-"));
        // git's detached HEAD is jj's @-.
        let git = vcs_git::GitRepository::discover(fixture.root()).expect("git sees it");
        let head = vcs::Repository::file_at(
            &git,
            camino::Utf8Path::new("a.txt"),
            &vcs::RevSpec::Expr("HEAD".to_owned()),
        )
        .expect("git reads HEAD");
        assert_eq!(head.as_deref(), Some(&b"committed\n"[..]));
    }

    #[test]
    fn the_nearest_repository_wins_when_one_nests_in_another() {
        let outer_jj = Fixture::new();
        let inner_git = vcs_git::testing::Fixture::new_in(outer_jj.root());
        let found = native::discover(inner_git.root()).expect("a repository is found");
        assert_eq!(found.kind(), RepoKind::Git, "git inside jj");
        assert_eq!(native::discover(outer_jj.root()).expect("the outer one").kind(), RepoKind::Jj);

        let outer_git = vcs_git::testing::Fixture::new();
        let inner_jj = Fixture::new_in(outer_git.root());
        let found = native::discover(inner_jj.root()).expect("a repository is found");
        assert_eq!(found.kind(), RepoKind::Jj, "jj inside git");
        assert_eq!(
            native::discover(outer_git.root()).expect("the outer one").kind(),
            RepoKind::Git
        );
    }

    #[test]
    fn a_saves_snapshot_takes_the_file_into_the_working_copy_commit() {
        let fixture = Fixture::new();
        fixture.commit("one", &[("a.txt", b"one\n")]);
        fixture.check_out_to_disk();
        let path = fixture.write("a.txt", b"saved\n");
        let working_copy =
            RunRepository::of_file(path.as_std_path()).working_copy().expect("a jj working copy");
        let before = fixture.operation_count();
        working_copy.snapshot().expect("the snapshot");
        assert_eq!(fixture.operation_count(), before + 1, "one snapshot operation");
        let tree = fixture.tree_text(&fixture.working_copy_commit());
        assert_eq!(tree.get("a.txt").map(String::as_str), Some("saved\n"));
    }

    #[test]
    fn a_snapshot_of_a_stale_working_copy_fails_and_names_it() {
        let fixture = Fixture::new();
        let one = fixture.commit_on(&[], "one", &[("a.txt", b"one\n")]);
        let two = fixture.commit_on(&[], "two", &[("a.txt", b"two\n")]);
        fixture.check_out(&[&one]);
        fixture.check_out_to_disk();
        // The view moves on; the files on disk stay at `one`.
        fixture.check_out(&[&two]);
        let path = fixture.write("a.txt", b"saved\n");
        let working_copy =
            RunRepository::of_file(path.as_std_path()).working_copy().expect("a jj working copy");
        let operations = fixture.operations();
        assert!(
            matches!(working_copy.snapshot(), Err(vcs::VcsError::StaleWorkspace(_))),
            "the snapshot refuses a stale working copy"
        );
        assert_eq!(fixture.operations(), operations, "nothing is written");
    }

    #[test]
    fn a_listing_snapshots_the_working_copy_first() {
        let fixture = Fixture::new();
        fixture.commit("one", &[("a.txt", b"1\n"), ("gone.txt", b"g\n")]);
        fixture.check_out_to_disk();
        fixture.write("a.txt", b"2\n");
        fixture.write("new.txt", b"n\n");
        std::fs::remove_file(fixture.root().join("gone.txt")).expect("removed");
        let before = fixture.operation_count();
        assert_eq!(
            listed(fixture.root(), None),
            (
                "@-".to_owned(),
                vec![
                    file("a.txt", Change::Modified, Content::Text),
                    file("gone.txt", Change::Deleted, Content::Text),
                    file("new.txt", Change::Added, Content::Text),
                ]
            )
        );
        assert_eq!(fixture.operation_count(), before + 1, "one snapshot operation");
    }

    /// `a.txt` conflicted in `@-`, a merge commit, and resolved on disk in `@`, which `jj new`
    /// started on it; the conflict as jj writes it to disk.
    fn conflicted_at_parent() -> (Fixture, String) {
        let fixture = Fixture::new();
        fixture.three_way("a.txt", [b"base\n", b"left\n", b"right\n"]);
        let merge = fixture.working_copy_commit();
        fixture.check_out(&[&merge]);
        fixture.check_out_to_disk();
        let markers = std::fs::read_to_string(fixture.root().join("a.txt")).expect("a.txt reads");
        assert!(markers.starts_with("<<<<<<< "), "{markers}");
        fixture.write("a.txt", b"resolved\n");
        (fixture, markers)
    }

    #[test]
    fn a_file_conflicted_at_the_revision_lists_as_text_and_loads_its_markers() {
        let (fixture, markers) = conflicted_at_parent();
        assert_eq!(
            listed(fixture.root(), None).1,
            [file("a.txt", Change::Modified, Content::Text)]
        );
        let diff = super::load_from(&listing(&fixture), "a.txt", "a.txt");
        assert_eq!((diff.left.content(), diff.left_at), (markers.as_str(), named("@-")));
    }

    #[test]
    fn a_file_conflicted_at_the_parent_compares_with_its_markers() {
        let (fixture, markers) = conflicted_at_parent();
        let diff = load(&fixture.root().join("a.txt"), None);
        assert_eq!((diff.left.content(), diff.left_at), (markers.as_str(), named("@-")));
    }

    #[test]
    fn a_file_conflicted_at_a_named_revision_compares_with_its_markers() {
        let (fixture, markers) = conflicted_at_parent();
        let diff = load(&fixture.root().join("a.txt"), Some("@-"));
        assert_eq!((diff.left.content(), diff.left_at), (markers.as_str(), named("@-")));
    }

    #[test]
    fn a_conflict_at_the_revision_names_where_jj_stores_it() {
        let (fixture, _) = conflicted_at_parent();
        let path = fixture.root().join("a.txt");
        assert_eq!(load(&path, Some("@-")).conflict, Some(vcs::RevSpec::Expr("@-".to_owned())));
    }

    #[test]
    fn a_file_at_the_revision_names_no_conflict() {
        let fixture = on_one();
        fixture.write("a.txt", b"edited\n");
        assert_eq!(load(&fixture.root().join("a.txt"), Some("@-")).conflict, None);
    }

    #[test]
    fn a_conflicted_operation_names_its_working_copy_commit() {
        let fixture = Fixture::new();
        fixture.three_way("a.txt", [b"a\n", b"left\n", b"right\n"]);
        fixture.check_out_to_disk();
        let path = fixture.root().join("a.txt");
        let conflicted = fixture.operation_ids()[0].clone();
        let mut repo = RunRepository::of_file(path.as_std_path());
        let (diff, commit) = native::load_at_operation(&mut repo, path.as_std_path(), &conflicted)
            .expect("the inputs load");
        assert_eq!(diff.conflict, Some(vcs::RevSpec::Commit(commit)));
    }

    /// A merge working copy whose parents conflict at `a.txt`, left before right, though jj
    /// lists right, the newer, first; the conflict as jj writes it to disk.
    fn conflicted_merge() -> (Fixture, String) {
        let fixture = Fixture::new();
        fixture.three_way("a.txt", [b"base\n", b"left\n", b"right\n"]);
        fixture.check_out_to_disk();
        let markers = std::fs::read_to_string(fixture.root().join("a.txt")).expect("a.txt reads");
        (fixture, markers)
    }

    #[test]
    fn a_merge_s_parents_conflict_as_jj_diff_reads_them_in_parent_order() {
        let (fixture, markers) = conflicted_merge();
        assert_eq!(listed(fixture.root(), None).1, [], "the file on disk is the parents' merge");
        let path = fixture.root().join("a.txt");
        assert_eq!(load(&path, None).left.content(), markers);
        assert_eq!(load(&path, Some("@-")).left.content(), markers);
    }

    #[test]
    fn a_listed_merge_keeps_its_parent_order_after_the_working_copy_moves() {
        let (fixture, markers) = conflicted_merge();
        fixture.write("a.txt", b"resolved\n");
        let listing = listing(&fixture);
        fixture.commit("elsewhere", &[("b.txt", b"b\n")]);
        let diff = super::load_from(&listing, "a.txt", "a.txt");
        assert_eq!((diff.left.content(), diff.left_at), (markers.as_str(), named("@-")));
    }

    #[test]
    fn a_conflicted_file_moved_on_disk_lists_as_a_rename() {
        let (fixture, markers) = conflicted_at_parent();
        std::fs::remove_file(fixture.root().join("a.txt")).expect("a.txt goes");
        // Not the same bytes, so the pairing compares contents.
        fixture.write("b.txt", format!("{markers}more\n").as_bytes());
        assert_eq!(
            listed(fixture.root(), None).1,
            [file("b.txt", Change::Renamed { from: "a.txt".into() }, Content::Text)]
        );
    }

    #[test]
    fn a_conflict_with_a_symlink_side_stays_special() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("a.txt", b"base\n")]);
        let left = fixture.commit_on(&[&base], "left", &[("a.txt", b"left\n")]);
        let right = fixture.commit_entries_on(
            &[&base],
            "right",
            &[("a.txt", vcs::testing::Entry::Symlink("b.txt"))],
        );
        fixture.check_out(&[&left, &right]);
        let merge = fixture.working_copy_commit();
        let resolved = fixture.commit_on(&[&merge], "resolve", &[("a.txt", b"resolved\n")]);
        fixture.edit(&resolved);
        fixture.check_out_to_disk();
        assert_eq!(
            listed(fixture.root(), None).1,
            [file("a.txt", Change::Modified, Content::Special)]
        );
        let refused = super::try_load(fixture.root().join("a.txt").as_std_path(), None);
        assert!(
            matches!(&refused, Err(NativeError::Vcs(VcsError::Conflicted { path, rev }))
                if path == "a.txt" && rev == "@-"),
            "{refused:?}"
        );
    }

    /// The listing of `fixture`'s working copy against `@-`.
    fn listing(fixture: &Fixture) -> native::Listing {
        let mut repo = RunRepository::find([fixture.root().as_std_path()]);
        native::changed_files(&mut repo, None).expect("listed")
    }

    #[test]
    fn a_listed_file_loads_from_the_commit_listed_though_at_minus_moved() {
        let fixture = Fixture::new();
        fixture.commit("one", &[("a.txt", b"one\n")]);
        fixture.check_out_to_disk();
        fixture.write("a.txt", b"edited\n");
        let listing = listing(&fixture);
        // `jj commit` from elsewhere: `@-` is now `two`.
        fixture.commit("two", &[("a.txt", b"two\n")]);
        let diff = super::load_from(&listing, "a.txt", "a.txt");
        assert_eq!((diff.left.content(), diff.left_at.clone()), ("one\n", named("@-")));
    }

    #[test]
    fn a_merge_working_copy_loads_from_the_merge_of_its_parents() {
        let fixture = Fixture::new();
        let left = fixture.commit_on(&[], "left", &[("a.txt", b"a\n")]);
        let right = fixture.commit_on(&[], "right", &[("b.txt", b"b\n")]);
        fixture.check_out(&[&left, &right]);
        fixture.check_out_to_disk();
        fixture.write("a.txt", b"edited\n");
        let listing = listing(&fixture);
        assert_eq!(
            listing.files.iter().map(ChangedFile::display_path).collect::<Vec<_>>(),
            ["a.txt"]
        );
        let diff = super::load_from(&listing, "a.txt", "a.txt");
        assert_eq!((diff.left.content(), diff.left_at.clone()), ("a\n", named("@-")));
        assert_eq!(super::load_from(&listing, "b.txt", "b.txt").left.content(), "b\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_deleted_retargeted_or_made_a_file_is_listed_as_special() {
        use std::os::unix::fs::symlink;
        use vcs::testing::Entry;
        let fixture = Fixture::new();
        fixture.commit_entries(
            "one",
            &[
                ("gone", Entry::Symlink("t")),
                ("moved", Entry::Symlink("t")),
                ("now-file", Entry::Symlink("t")),
                ("same", Entry::Symlink("t")),
                ("t", Entry::File(b"t\n")),
            ],
        );
        fixture.check_out_to_disk();
        let root = fixture.root().as_std_path();
        for path in ["gone", "moved", "now-file"] {
            std::fs::remove_file(root.join(path)).expect("removed");
        }
        symlink("u", root.join("moved")).expect("moved");
        fixture.write("now-file", b"f\n");
        symlink("t", root.join("added")).expect("added");
        assert_eq!(
            listed(fixture.root(), None).1,
            [
                file("added", Change::Added, Content::Special),
                file("gone", Change::Deleted, Content::Special),
                file("moved", Change::Modified, Content::Special),
                file("now-file", Change::Modified, Content::Special),
            ]
        );
    }

    #[test]
    fn a_submodule_moved_in_the_working_copy_is_listed_as_special() {
        use vcs::testing::Entry;
        let fixture = Fixture::new();
        let plain = Entry::File(b"f\n");
        fixture.commit_entries("one", &[("f.txt", plain), ("sub", Entry::Submodule)]);
        // jj leaves a submodule's directory alone; its commit moves in `@`.
        fixture.amend_entries(
            &fixture.working_copy_commit(),
            &[("f.txt", plain), ("sub", Entry::SubmoduleMoved)],
        );
        fixture.check_out_to_disk();
        assert_eq!(
            listed(fixture.root(), None).1,
            [file("sub", Change::Modified, Content::Special)]
        );
    }

    #[test]
    fn a_copy_of_a_file_edited_on_disk_is_a_copy_after_the_snapshot() {
        let fixture = Fixture::new();
        fixture.commit("one", &[("src/a.rs", b"fn a() {}\n")]);
        fixture.check_out_to_disk();
        fixture.write("src/a.rs", b"fn a() {}\nfn b() {}\n");
        fixture.write("lib/c.rs", b"fn a() {}\nfn b() {}\n");
        assert_eq!(
            listed(fixture.root(), None).1,
            [
                file("lib/c.rs", Change::Copied { from: "src/a.rs".into() }, Content::Text),
                file("src/a.rs", Change::Modified, Content::Text),
            ]
        );
    }

    #[test]
    fn a_file_moved_on_disk_is_a_rename_after_the_snapshot() {
        let fixture = Fixture::new();
        fixture.commit("one", &[("src/old.rs", b"fn a() {}\n")]);
        fixture.check_out_to_disk();
        std::fs::remove_file(fixture.root().join("src/old.rs")).expect("removed");
        fixture.write("lib/new.rs", b"fn a() {}\n");
        assert_eq!(
            listed(fixture.root(), None).1,
            [file("lib/new.rs", Change::Renamed { from: "src/old.rs".into() }, Content::Text)]
        );
    }
}

/// The left side at the revision `name`, where the file exists.
fn named(name: &str) -> LeftAt {
    LeftAt { revision: Revision::Named(name.to_owned()), exists: true }
}

/// The left side at the revision `name`, where the file does not exist.
fn absent(name: &str) -> LeftAt {
    LeftAt { revision: Revision::Named(name.to_owned()), exists: false }
}
