//! The paths that `absorb`, `split` and a selection in a jj commit take (spec §7.5): a path goes
//! by its names, so a symbolic link is the link itself.

use std::path::{Path, PathBuf};

use merge_session::jj_native::{self, Placement, SplitRequest};
use merge_session::repository::Discovery;
use merge_session::resolve::ResolveError;

/// The changes at or below `path` that a split of `rev` lists.
fn split(
    cwd: &Path,
    path: &Path,
    rev: Option<&str>,
    discovery: &Discovery,
) -> Result<Vec<PathBuf>, ResolveError> {
    let request = SplitRequest {
        rev,
        paths: &[],
        commits: &[],
        to: &[],
        lines: &[],
        placement: Placement::default(),
        apply: false,
        listed_at: None,
    };
    let listed = jj_native::split(cwd, &[path.to_owned()], &request, discovery)?;
    Ok(listed.changes.into_iter().map(|change| change.path.into()).collect())
}

mod git {
    use std::path::Path;

    use merge_session::repository::Discovery;
    use merge_session::resolve::ResolveError;
    use vcs::VcsError;
    use vcs_git::testing::Fixture;

    use super::split;

    /// The files of `HEAD` and of the index: one file in each of two directories.
    fn committed() -> Fixture {
        let fixture = Fixture::new();
        let files: &[(&str, &[u8])] = &[("dir/a", b"a\n"), ("other/a", b"other\n")];
        fixture.commit("one", files);
        fixture.stage(files);
        fixture.write("dir/a", b"a\n");
        fixture.write("other/a", b"other\n");
        fixture
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_the_path_itself() {
        let fixture = committed();
        let root = fixture.root().as_std_path();
        fixture.write("other/a", b"changed\n");
        std::os::unix::fs::symlink("../other/a", root.join("dir/link")).expect("a link");
        let link = Path::new("dir/link");
        let discovery = Discovery::default();
        assert_eq!(split(root, link, None, &discovery).expect("listed"), [link]);
    }

    /// A link takes the place of the directory, so `dir/a` is deleted.
    #[cfg(unix)]
    #[test]
    fn a_path_behind_a_link_on_disk_is_the_path_in_head() {
        let fixture = committed();
        let root = fixture.root().as_std_path();
        fixture.write("other/a", b"changed\n");
        std::fs::remove_dir_all(root.join("dir")).expect("removed");
        std::os::unix::fs::symlink("other", root.join("dir")).expect("a link");
        let path = Path::new("dir/a");
        let discovery = Discovery::default();
        assert_eq!(split(root, path, None, &discovery).expect("listed"), [path]);
    }

    #[test]
    fn a_path_outside_the_repository_is_refused() {
        let fixture = committed();
        let root = fixture.root().as_std_path();
        let error = split(root, Path::new(".."), None, &Discovery::default()).expect_err("refused");
        assert!(matches!(error, ResolveError::Vcs(VcsError::OutsideRepository(_))), "{error}");
    }

    /// The usual disks of these systems ignore the case of a name.
    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn a_name_in_another_case_is_the_name_on_disk() {
        let fixture = committed();
        let root = fixture.root().as_std_path();
        fixture.write("dir/a", b"changed\n");
        let listed = split(root, Path::new("DIR/A"), None, &Discovery::default());
        assert_eq!(listed.expect("listed"), [Path::new("dir").join("a")]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_link_in_another_case_is_the_link_on_disk() {
        let fixture = committed();
        let root = fixture.root().as_std_path();
        std::os::unix::fs::symlink("../other/a", root.join("dir/link")).expect("a link");
        let listed = split(root, Path::new("DIR/LINK"), None, &Discovery::default());
        assert_eq!(listed.expect("listed"), [Path::new("dir/link")]);
    }
}

mod jj_repo {
    use std::path::{Path, PathBuf};

    use merge_session::commit_select;
    use merge_session::edit_tree::TreeError;
    use merge_session::invocation::SelectParts;
    use merge_session::jj_native::{self, AbsorbRequest};
    use merge_session::repository::Discovery;
    use merge_session::resolve::ResolveError;
    use vcs::VcsError;
    use vcs::testing::Entry;
    use vcs_jj::config::ConfigEnv;
    use vcs_jj::testing::Fixture;

    /// The commit whose changes the forms list.
    const SOURCE: &str = "@-";

    fn discovery() -> Discovery {
        Discovery::new(ConfigEnv::default())
    }

    fn selection(cwd: &Path, path: &Path) -> Result<Vec<PathBuf>, TreeError> {
        let select =
            SelectParts { from: SOURCE.to_owned(), into: None, paths: vec![path.to_owned()] };
        let opened = commit_select::open(cwd, &select, &discovery())?;
        let entries = opened.selection.tree.entries();
        Ok(entries.iter().map(|entry| entry.path().to_owned()).collect())
    }

    fn split(cwd: &Path, path: &Path) -> Result<Vec<PathBuf>, ResolveError> {
        super::split(cwd, path, Some(SOURCE), &discovery())
    }

    fn absorb(cwd: &Path, path: &Path) -> Result<Vec<PathBuf>, ResolveError> {
        let request = AbsorbRequest { from: Some(SOURCE), ..AbsorbRequest::default() };
        let listed = jj_native::absorb(cwd, &[path.to_owned()], &request, &discovery())?;
        Ok(listed.hunks.into_iter().map(|hunk| hunk.path.into()).collect())
    }

    /// Each form lists only `expected` for `path`.
    fn assert_listed(cwd: &Path, path: &Path, expected: &Path) {
        assert_eq!(selection(cwd, path).expect("opens"), [expected], "selection");
        assert_eq!(split(cwd, path).expect("listed"), [expected], "split");
        assert_eq!(absorb(cwd, path).expect("listed"), [expected], "absorb");
    }

    /// A commit that adds `entries`, on disk.
    fn added(entries: &[(&str, Entry)]) -> Fixture {
        let fixture = Fixture::new();
        let base = fixture.commit("base\n", &[]);
        let source = fixture.commit_entries_on(&[&base], "source\n", entries);
        fixture.check_out(&[&source]);
        fixture.check_out_to_disk();
        fixture
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_the_path_itself() {
        let target = ("target", Entry::File(b"text\n"));
        let fixture = added(&[("dir/link", Entry::Symlink("../target")), target]);
        let root = fixture.root().as_std_path();
        let link = Path::new("dir/link");
        assert_listed(root, link, link);
        assert_listed(root, &root.join(link), link);
        assert_listed(&root.join("dir"), Path::new("link"), link);
    }

    /// `@` has a link in place of a directory of the commit.
    #[cfg(unix)]
    #[test]
    fn a_path_behind_a_link_on_disk_is_the_path_in_the_commit() {
        let fixture =
            added(&[("dir/a", Entry::File(b"a\n")), ("other/a", Entry::File(b"other\n"))]);
        let root = fixture.root().as_std_path();
        std::fs::remove_dir_all(root.join("dir")).expect("removed");
        std::os::unix::fs::symlink("other", root.join("dir")).expect("a link");
        let path = Path::new("dir/a");
        assert_listed(root, path, path);
    }

    #[test]
    fn a_path_outside_the_repository_is_refused() {
        let fixture = added(&[("a", Entry::File(b"a\n"))]);
        let (root, above) = (fixture.root().as_std_path(), Path::new(".."));
        let error = selection(root, above).expect_err("refused");
        assert!(matches!(error, TreeError::Vcs(VcsError::OutsideRepository(_))), "{error}");
        let error = absorb(root, above).expect_err("refused");
        assert!(matches!(error, ResolveError::Vcs(VcsError::OutsideRepository(_))), "{error}");
    }

    /// The usual disks of these systems ignore the case of a name.
    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn a_name_in_another_case_is_the_name_on_disk() {
        let fixture = added(&[("dir/a", Entry::File(b"a\n"))]);
        let root = fixture.root().as_std_path();
        assert_listed(root, Path::new("DIR/A"), &Path::new("dir").join("a"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_link_in_another_case_is_the_link_on_disk() {
        let target = ("target", Entry::File(b"text\n"));
        let fixture = added(&[("dir/link", Entry::Symlink("../target")), target]);
        let root = fixture.root().as_std_path();
        assert_listed(root, Path::new("DIR/LINK"), Path::new("dir/link"));
        assert_listed(&root.join("dir"), Path::new("LINK"), Path::new("dir/link"));
    }

    /// The disk also takes the two Unicode forms of an accented letter for one name.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_link_in_another_unicode_form_is_the_link_on_disk() {
        let fixture = added(&[("caf\u{e9}", Entry::Symlink("gone"))]);
        let root = fixture.root().as_std_path();
        assert_listed(root, Path::new("cafe\u{301}"), Path::new("caf\u{e9}"));
    }

    /// The names after the link have no entry on disk, so they stay as given.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_path_behind_a_link_in_another_case_has_the_name_of_the_link_on_disk() {
        let fixture =
            added(&[("dir/a", Entry::File(b"a\n")), ("other/a", Entry::File(b"other\n"))]);
        let root = fixture.root().as_std_path();
        std::fs::remove_dir_all(root.join("dir")).expect("removed");
        std::os::unix::fs::symlink("other", root.join("dir")).expect("a link");
        assert_listed(root, Path::new("DIR/a"), Path::new("dir/a"));
    }
}
