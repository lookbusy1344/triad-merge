//! The VCS conformance suite (spec §8.8, DESIGN.md §A7.1): one set of checks, written against the
//! `vcs` trait, run on git, colocated jj and internal jj repositories found through
//! `native::discover`. A subset runs on jj's experimental simple store, which has no git.

#![expect(clippy::panic, reason = "test helpers outside `#[test]` panic on a failed check")]

use camino::{Utf8Path, Utf8PathBuf};
use merge_session::native;
use merge_session::repository::{Discovery, RunRepository};
use vcs::testing::Entry;
use vcs::{Annotation, CommitId, RepoKind, Repository, RevSpec, TermContent, Timestamp, VcsError};
use vcs_jj::config::ConfigEnv;

/// jj shows change IDs with at least this many characters.
const SHORT_ID: usize = 8;
/// git shortens commit IDs to at least this many characters (`core.abbrev`).
const GIT_SHORT_ID: usize = 7;
/// The jj fixture's commit timestamp, 2001-02-03T04:05:06+00:00, in seconds since the epoch.
const JJ_FIXTURE_SECONDS: i64 = 981_173_106;

/// A repository of one backend, built for the checks: what each backend builds its own way.
/// A new backend joins the suite with one impl and one line in [`suite!`].
trait Fixture {
    fn root(&self) -> &Utf8Path;

    fn write(&self, path: &str, bytes: &[u8]) -> Utf8PathBuf;

    fn kind(&self) -> RepoKind;

    /// Commit `files` as the whole tree, leaving the working copy clean on top of it. Returns
    /// the title the parent's `Term` should give: the branch for git, the change ID and
    /// summary for jj.
    fn commit(&self, message: &str, files: &[(&str, &[u8])]) -> String;

    /// Commit `entries` as the whole tree, as [`Fixture::commit`] does.
    fn commit_entries(&self, message: &str, entries: &[(&str, Entry)]);

    /// The commit `back` generations before the latest, as a revision expression in the
    /// backend's syntax.
    fn expr(&self, back: usize) -> String;

    /// Commit `files` as the whole tree, as [`Fixture::commit`] does. Returns the full commit
    /// ID in hex, and for jj the change ID as jj shows it.
    fn commit_ids(&self, message: &str, files: &[(&str, &[u8])]) -> (String, Option<String>);

    /// Commit `base` as `one`, then `left` on it as the latest commit's first parent and
    /// `right` on it beside, then their merge `merged` as the latest commit. Returns the full
    /// IDs of `one`, `left` and `right`.
    fn fork_and_merge(&self, path: &str, terms: [&[u8]; 4]) -> [String; 3];

    /// A merge stopped on conflicts whose terms are `base`, `left` and `right`, the whole
    /// trees, with `clean` the same in every term. git: `HEAD` holds the left side and the
    /// index the stages; jj: the working copy is a merge of the left and right commits.
    fn stop_on_terms(
        &self,
        clean: &[(&str, &[u8])],
        conflicts: &[(&str, [Option<Entry>; 3])],
        terms: [Vec<(&str, Entry)>; 3],
    );

    /// Write the working copy to disk as the VCS leaves it, so a snapshot finds it fresh:
    /// jj's working-copy commit. git's working tree is on disk already.
    fn check_out_to_disk(&self);

    /// After a commit of `committed`, record `staged` over it where the VCS has an index:
    /// git stages it; jj, with no index, writes its working copy to disk.
    fn stage_over(&self, committed: &[(&str, &[u8])], staged: &[(&str, &[u8])]);

    /// A criss-cross: `one`, its children `b1` and `c1`, then two merges of them, `b2` and
    /// `c2`. Returns the full IDs of `b1`, `c1`, `b2` and `c2`.
    fn criss_cross(&self) -> [String; 4];

    /// The fixture's commit time, in seconds since the epoch.
    fn commit_seconds(&self) -> i64;

    /// The parent revision of the working copy: git's `HEAD`, jj's `@-`.
    fn parent_expr(&self) -> &'static str;
}

impl dyn Fixture + '_ {
    /// The commit `back` generations before the latest, in the backend's syntax.
    fn rev(&self, back: usize) -> RevSpec {
        RevSpec::Expr(self.expr(back))
    }

    /// A merge stopped on `conflicts`, each a file's base, left and right (`None`: absent),
    /// with `clean` the same in every term ([`Fixture::stop_on_terms`]).
    fn stop_on_conflicts(&self, clean: &[(&str, &[u8])], conflicts: &[(&str, [Option<Entry>; 3])]) {
        let term = |n: usize| -> Vec<(&str, Entry)> {
            Entry::files(clean)
                .into_iter()
                .chain(
                    conflicts
                        .iter()
                        .filter_map(|&(path, terms)| terms[n].map(|entry| (path, entry))),
                )
                .collect()
        };
        self.stop_on_terms(clean, conflicts, [0, 1, 2].map(term));
    }

    /// [`Fixture::stop_on_conflicts`], with the working copy written to disk as the VCS leaves
    /// it.
    fn stop_on_disk(&self, clean: &[(&str, &[u8])], conflicts: &[(&str, [Option<Entry>; 3])]) {
        self.stop_on_conflicts(clean, conflicts);
        self.check_out_to_disk();
    }

    /// The fixture's commit time.
    fn time(&self) -> Timestamp {
        Timestamp { seconds: self.commit_seconds(), offset_seconds: 0 }
    }

    fn open(&self) -> Box<dyn Repository> {
        native::discover(self.root()).expect("the repository is found")
    }

    /// The repository as `resolve` opens it to write, with jj's default config.
    fn open_run(&self) -> RunRepository {
        Discovery::new(ConfigEnv::default()).find([self.root().as_std_path()])
    }

    /// Commit `committed` as the whole tree, then leave the working copy on disk holding
    /// `disk`: committed files missing from it are deleted. git stages `staged` over the
    /// commit; jj snapshots, so every file on disk is tracked.
    fn change_on_disk(
        &self,
        committed: &[(&str, &[u8])],
        staged: &[(&str, &[u8])],
        disk: &[(&str, &[u8])],
    ) {
        self.commit("one", committed);
        self.stage_over(committed, staged);
        for (path, _) in committed {
            let file = self.root().join(path);
            if file.exists() {
                std::fs::remove_file(file).expect("the file is removed");
            }
        }
        for (path, bytes) in disk {
            self.write(path, bytes);
        }
        let mut run = self.open_run();
        run.require_mut().expect("the repository opens").snapshot().expect("the snapshot");
    }

    /// The parent revision of the working copy.
    fn parent(&self) -> RevSpec {
        RevSpec::Expr(self.parent_expr().to_owned())
    }
}

impl Fixture for vcs_git::testing::Fixture {
    fn root(&self) -> &Utf8Path {
        self.root()
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Utf8PathBuf {
        self.write(path, bytes)
    }

    fn kind(&self) -> RepoKind {
        RepoKind::Git
    }

    fn commit(&self, message: &str, files: &[(&str, &[u8])]) -> String {
        self.commit(message, files);
        self.stage(files);
        "main".to_owned()
    }

    fn commit_entries(&self, message: &str, entries: &[(&str, Entry)]) {
        self.commit_entries(message, entries);
        self.stage_entries(entries);
    }

    fn expr(&self, back: usize) -> String {
        format!("HEAD~{back}")
    }

    fn commit_ids(&self, message: &str, files: &[(&str, &[u8])]) -> (String, Option<String>) {
        (self.commit(message, files).to_string(), None)
    }

    fn fork_and_merge(&self, path: &str, [base, left, right, merged]: [&[u8]; 4]) -> [String; 3] {
        let one = self.commit("one", &[(path, base)]);
        let left = self.commit("left", &[(path, left)]);
        let right = self.commit_on(&[one], "right", &[(path, right)]);
        self.merge(&[left, right], "merge", &[(path, merged)]);
        [one, left, right].map(|id| id.to_string())
    }

    fn stop_on_terms(
        &self,
        clean: &[(&str, &[u8])],
        conflicts: &[(&str, [Option<Entry>; 3])],
        [base, left, _]: [Vec<(&str, Entry)>; 3],
    ) {
        self.commit_entries("base", &base);
        self.commit_entries("left", &left);
        self.stage_conflicts(clean, conflicts);
    }

    fn check_out_to_disk(&self) {}

    fn stage_over(&self, committed: &[(&str, &[u8])], staged: &[(&str, &[u8])]) {
        let index: Vec<_> = committed
            .iter()
            .filter(|(path, _)| !staged.iter().any(|(s, _)| s == path))
            .chain(staged)
            .copied()
            .collect();
        self.stage(&index);
    }

    fn criss_cross(&self) -> [String; 4] {
        let file = |bytes: &'static [u8]| [("a.txt", bytes)];
        let one = self.commit("one", &file(b"a\n"));
        let b1 = self.commit_on(&[one], "b1", &file(b"b\n"));
        let c1 = self.commit_on(&[one], "c1", &file(b"c\n"));
        let b2 = self.commit_on(&[b1, c1], "b2", &file(b"b\n"));
        let c2 = self.commit_on(&[c1, b1], "c2", &file(b"c\n"));
        [b1, c1, b2, c2].map(|id| id.to_string())
    }

    fn commit_seconds(&self) -> i64 {
        0
    }

    fn parent_expr(&self) -> &'static str {
        "HEAD"
    }
}

impl Fixture for vcs_jj::testing::Fixture {
    fn root(&self) -> &Utf8Path {
        self.root()
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Utf8PathBuf {
        self.write(path, bytes)
    }

    fn kind(&self) -> RepoKind {
        RepoKind::Jj
    }

    fn commit(&self, message: &str, files: &[(&str, &[u8])]) -> String {
        let committed = self.commit(message, files);
        format!("{} {message}", &committed.change_id[..SHORT_ID])
    }

    fn commit_entries(&self, message: &str, entries: &[(&str, Entry)]) {
        self.commit_entries(message, entries);
    }

    fn expr(&self, back: usize) -> String {
        format!("@-{}", "-".repeat(back))
    }

    fn commit_ids(&self, message: &str, files: &[(&str, &[u8])]) -> (String, Option<String>) {
        let committed = self.commit(message, files);
        let change = committed.change_id[..SHORT_ID].to_owned();
        (committed.commit, Some(change))
    }

    fn fork_and_merge(&self, path: &str, [base, left, right, merged]: [&[u8]; 4]) -> [String; 3] {
        let one = self.commit("one", &[(path, base)]);
        let left = self.commit("left", &[(path, left)]);
        let right = self.commit_on(&[&one], "right", &[(path, right)]);
        let merge = self.commit_on(&[&left, &right], "merge", &[(path, merged)]);
        self.check_out(&[&merge]);
        [one, left, right].map(|committed| committed.commit)
    }

    fn stop_on_terms(
        &self,
        _: &[(&str, &[u8])],
        _: &[(&str, [Option<Entry>; 3])],
        [base, left, right]: [Vec<(&str, Entry)>; 3],
    ) {
        let base = self.commit_entries_on(&[], "base", &base);
        let left = self.commit_entries_on(&[&base], "left", &left);
        let right = self.commit_entries_on(&[&base], "right", &right);
        self.check_out(&[&left, &right]);
    }

    fn check_out_to_disk(&self) {
        self.check_out_to_disk();
    }

    fn stage_over(&self, _: &[(&str, &[u8])], _: &[(&str, &[u8])]) {
        self.check_out_to_disk();
    }

    fn criss_cross(&self) -> [String; 4] {
        let file = |bytes: &'static [u8]| [("a.txt", bytes)];
        let one = self.commit_on(&[], "one", &file(b"a\n"));
        let b1 = self.commit_on(&[&one], "b1", &file(b"b\n"));
        let c1 = self.commit_on(&[&one], "c1", &file(b"c\n"));
        let b2 = self.commit_on(&[&b1, &c1], "b2", &file(b"b\n"));
        let c2 = self.commit_on(&[&c1, &b1], "c2", &file(b"c\n"));
        [b1, c1, b2, c2].map(|committed| committed.commit)
    }

    fn commit_seconds(&self) -> i64 {
        JJ_FIXTURE_SECONDS
    }

    fn parent_expr(&self) -> &'static str {
        "@-"
    }
}

fn changed(repo: &dyn Repository, rev: &RevSpec) -> Vec<String> {
    let paths = repo.changed_paths(rev).expect("the paths are listed");
    paths.into_iter().map(Utf8PathBuf::into_string).collect()
}

fn the_changed_paths_are_the_files_the_working_copy_changed(fixture: &dyn Fixture) {
    let committed: &[(&str, &[u8])] =
        &[("a.txt", b"1\n"), ("gone.txt", b"g\n"), ("same.txt", b"s\n"), ("sub/s.txt", b"s\n")];
    // git: the new file is staged; the edit and the delete are not.
    let staged: &[(&str, &[u8])] = &[("new.txt", b"n\n")];
    let disk: &[(&str, &[u8])] =
        &[("a.txt", b"2\n"), ("same.txt", b"s\n"), ("sub/s.txt", b"s\n"), ("new.txt", b"n\n")];
    fixture.change_on_disk(committed, staged, disk);
    let repo = fixture.open();
    assert_eq!(changed(repo.as_ref(), &fixture.parent()), ["a.txt", "gone.txt", "new.txt"]);
}

fn a_renamed_file_lists_both_paths(fixture: &dyn Fixture) {
    // git: staged, as `git mv` leaves it, which git's status pairs as a rename.
    let body: &[(&str, &[u8])] = &[("new.txt", b"body\n")];
    fixture.change_on_disk(&[("old.txt", b"body\n")], body, body);
    assert_eq!(changed(fixture.open().as_ref(), &fixture.parent()), ["new.txt", "old.txt"]);
}

fn a_staged_change_counts_as_a_change(fixture: &dyn Fixture) {
    // jj has no index: the change is simply in the working copy.
    let committed: &[(&str, &[u8])] = &[("a.txt", b"1\n"), ("b.txt", b"b\n")];
    fixture.change_on_disk(
        committed,
        &[("a.txt", b"2\n")],
        &[("a.txt", b"2\n"), ("b.txt", b"b\n")],
    );
    assert_eq!(changed(fixture.open().as_ref(), &fixture.parent()), ["a.txt"]);
}

fn a_clean_working_copy_has_no_changed_paths(fixture: &dyn Fixture) {
    let files: &[(&str, &[u8])] = &[("a.txt", b"1\n"), ("sub/b.txt", b"b\n")];
    fixture.change_on_disk(files, &[], files);
    assert_eq!(changed(fixture.open().as_ref(), &fixture.parent()), Vec::<String>::new());
}

fn changed_paths_come_in_path_order(fixture: &dyn Fixture) {
    let committed: &[(&str, &[u8])] = &[("a-b", b"1\n"), ("a/c", b"1\n"), ("z", b"1\n")];
    let disk: &[(&str, &[u8])] = &[("a-b", b"2\n"), ("a/c", b"2\n"), ("z", b"2\n")];
    fixture.change_on_disk(committed, &[], disk);
    assert_eq!(changed(fixture.open().as_ref(), &fixture.parent()), ["a/c", "a-b", "z"]);
}

fn changed_paths_compare_with_any_revision(fixture: &dyn Fixture) {
    fixture.commit("old", &[("a.txt", b"1\n")]);
    let files: &[(&str, &[u8])] = &[("a.txt", b"2\n"), ("b.txt", b"b\n")];
    fixture.change_on_disk(files, &[], files);
    let repo = fixture.open();
    assert_eq!(changed(repo.as_ref(), &fixture.rev(1)), ["a.txt", "b.txt"]);
    assert_eq!(changed(repo.as_ref(), &fixture.rev(0)), Vec::<String>::new());
}

fn an_untracked_file_is_listed_only_where_the_vcs_tracks_it(fixture: &dyn Fixture) {
    let files: &[(&str, &[u8])] = &[("a.txt", b"1\n")];
    fixture.change_on_disk(files, &[], &[("a.txt", b"1\n"), ("untracked.txt", b"u\n")]);
    let expected: &[&str] = match fixture.kind() {
        // git leaves an untracked file out, as `git diff` does.
        RepoKind::Git => &[],
        // jj's snapshot tracks every file it does not ignore.
        RepoKind::Jj => &["untracked.txt"],
    };
    assert_eq!(changed(fixture.open().as_ref(), &fixture.parent()), expected);
}

fn changed_paths_against_the_index_leave_out_staged_changes(fixture: &dyn Fixture) {
    let committed: &[(&str, &[u8])] = &[("a.txt", b"1\n"), ("b.txt", b"1\n")];
    let disk: &[(&str, &[u8])] = &[("a.txt", b"2\n"), ("b.txt", b"2\n")];
    fixture.change_on_disk(committed, &[("a.txt", b"2\n")], disk);
    let listed = fixture.open().changed_paths(&RevSpec::Index);
    match (fixture.kind(), listed) {
        (RepoKind::Git, Ok(paths)) => assert_eq!(paths, [Utf8PathBuf::from("b.txt")]),
        (RepoKind::Jj, Err(VcsError::NoIndex("jj"))) => {}
        (_, other) => panic!("unexpected {other:?}"),
    }
}

fn changed_paths_name_an_unknown_revision(fixture: &dyn Fixture) {
    fixture.commit("one", &[("a.txt", b"a\n")]);
    match fixture.open().changed_paths(&RevSpec::Expr("nope".to_owned())) {
        Err(VcsError::UnknownRevision(rev)) => assert_eq!(rev, "nope"),
        other => panic!("expected UnknownRevision, got {other:?}"),
    }
}

fn an_entry_names_its_kind_at_a_revision(fixture: &dyn Fixture) {
    use vcs::EntryKind::{Directory, Submodule, Symlink};
    fixture.commit_entries(
        "one",
        &[
            ("a.txt", Entry::File(b"a\n")),
            ("run.sh", Entry::Executable(b"x\n")),
            ("link", Entry::Symlink("a.txt")),
            ("sub", Entry::Submodule),
            ("dir/f.txt", Entry::File(b"f\n")),
        ],
    );
    let repo = fixture.open();
    let at = |path: &str| {
        repo.entry_at(Utf8Path::new(path), &fixture.rev(0)).expect("the read succeeds")
    };
    assert_eq!(at("a.txt"), TermContent::File { bytes: b"a\n".to_vec(), executable: false });
    assert_eq!(at("run.sh"), TermContent::File { bytes: b"x\n".to_vec(), executable: true });
    assert_eq!(at("link"), TermContent::Other(Symlink));
    assert_eq!(at("sub"), TermContent::Other(Submodule));
    assert_eq!(at("dir"), TermContent::Other(Directory));
    assert_eq!(at("missing"), TermContent::Absent);
    assert_eq!(at("dir/missing"), TermContent::Absent);
}

fn an_entry_at_an_unknown_revision_or_outside_is_refused(fixture: &dyn Fixture) {
    fixture.commit("one", &[("a.txt", b"a\n")]);
    let repo = fixture.open();
    match repo.entry_at(Utf8Path::new("a.txt"), &RevSpec::Expr("nope".to_owned())) {
        Err(VcsError::UnknownRevision(rev)) => assert_eq!(rev, "nope"),
        other => panic!("expected UnknownRevision, got {other:?}"),
    }
    match repo.entry_at(Utf8Path::new("../a.txt"), &fixture.rev(0)) {
        Err(VcsError::OutsideRepository(path)) => assert_eq!(path, "../a.txt"),
        other => panic!("expected OutsideRepository, got {other:?}"),
    }
}

fn a_tree_reads_its_revision_as_it_was_when_taken(fixture: &dyn Fixture) {
    fixture.commit("one", &[("a.txt", b"1\n"), ("dir/b.txt", b"b\n")]);
    let repo = fixture.open();
    let tree = repo.tree(&fixture.rev(0)).expect("the tree is taken");
    // The revision moves on after the tree was taken.
    fixture.commit("two", &[("a.txt", b"2\n")]);
    let at = |path: &str| tree.entry(Utf8Path::new(path)).expect("the read succeeds");
    assert_eq!(at("a.txt"), file(b"1\n"));
    assert_eq!(at("dir/b.txt"), file(b"b\n"));
    assert_eq!(at("dir"), TermContent::Other(vcs::EntryKind::Directory));
    assert_eq!(at("missing"), TermContent::Absent);
    match tree.entry(Utf8Path::new("../a.txt")) {
        Err(VcsError::OutsideRepository(path)) => assert_eq!(path, "../a.txt"),
        other => panic!("expected OutsideRepository, got {other:?}"),
    }
}

fn a_tree_at_an_unknown_revision_is_refused(fixture: &dyn Fixture) {
    fixture.commit("one", &[("a.txt", b"a\n")]);
    match fixture.open().tree(&RevSpec::Expr("nope".to_owned())).err() {
        Some(VcsError::UnknownRevision(rev)) => assert_eq!(rev, "nope"),
        other => panic!("expected UnknownRevision, got {other:?}"),
    }
}

fn the_empty_tree_holds_nothing_and_every_file_differs_from_it(fixture: &dyn Fixture) {
    let files: &[(&str, &[u8])] = &[("a.txt", b"1\n"), ("sub/b.txt", b"b\n")];
    fixture.change_on_disk(files, &[], files);
    let repo = fixture.open();
    let tree = repo.tree(&RevSpec::Empty).expect("the empty tree");
    assert_eq!(tree.entry(Utf8Path::new("a.txt")).expect("read"), TermContent::Absent);
    assert_eq!(read(repo.as_ref(), "a.txt", &RevSpec::Empty), None);
    assert_eq!(changed(repo.as_ref(), &RevSpec::Empty), ["a.txt", "sub/b.txt"]);
}

fn a_pinned_revision_keeps_its_commit_when_the_revision_moves(fixture: &dyn Fixture) {
    let (first, _) = fixture.commit_ids("one", &[("a.txt", b"1\n")]);
    let repo = fixture.open();
    let pinned = repo.pin(&fixture.expr(0)).expect("the revision resolves");
    assert_eq!(pinned.name, fixture.expr(0));
    assert_eq!(pinned.rev, RevSpec::Commit(CommitId::new(first)));
    fixture.commit("two", &[("a.txt", b"2\n")]);
    assert_eq!(read(fixture.open().as_ref(), "a.txt", &pinned.rev).as_deref(), Some(&b"1\n"[..]));
}

fn pinning_an_unknown_revision_names_it(fixture: &dyn Fixture) {
    fixture.commit("one", &[("a.txt", b"a\n")]);
    match fixture.open().pin("nope") {
        Err(VcsError::UnknownRevision(rev)) => assert_eq!(rev, "nope"),
        other => panic!("expected UnknownRevision, got {other:?}"),
    }
}

fn the_default_base_is_the_working_copy_s_parent_by_its_name(fixture: &dyn Fixture) {
    fixture.commit("one", &[("a.txt", b"1\n")]);
    let (second, _) = fixture.commit_ids("two", &[("a.txt", b"2\n")]);
    let base = fixture.open().default_base().expect("the base resolves");
    let RevSpec::Expr(name) = fixture.parent() else { panic!("the parent is an expression") };
    assert_eq!(base.name, name);
    assert_eq!(base.rev, RevSpec::Commit(CommitId::new(second)));
}

fn a_new_repository_s_default_base_holds_no_file(fixture: &dyn Fixture) {
    let repo = fixture.open();
    let base = repo.default_base().expect("the base resolves");
    let tree = repo.tree(&base.rev).expect("the tree is taken");
    assert_eq!(tree.entry(Utf8Path::new("a.txt")).expect("read"), TermContent::Absent);
    if fixture.kind() == RepoKind::Git {
        // `HEAD` names no commit before the first.
        assert_eq!(base.rev, RevSpec::Empty);
    }
}

fn the_working_tree_is_the_vcs_s_own_record_of_the_working_copy(fixture: &dyn Fixture) {
    fixture.change_on_disk(&[("a.txt", b"1\n")], &[("a.txt", b"2\n")], &[("a.txt", b"3\n")]);
    let repo = fixture.open();
    let tree = repo.working_tree().expect("the working tree is taken");
    let expected: &[u8] = match fixture.kind() {
        // git's index holds the staged file.
        RepoKind::Git => b"2\n",
        // jj's working-copy commit holds the file on disk, as the snapshot took it.
        RepoKind::Jj => b"3\n",
    };
    assert_eq!(tree.entry(Utf8Path::new("a.txt")).expect("read"), file(expected));
}

fn read(repo: &dyn Repository, path: &str, rev: &RevSpec) -> Option<Vec<u8>> {
    repo.file_at(Utf8Path::new(path), rev).expect("the read succeeds")
}

fn discovery_climbs_from_a_subdirectory(fixture: &dyn Fixture) {
    fixture.commit("one", &[("src/deep/a.txt", b"a\n")]);
    let deep = fixture.write("src/deep/a.txt", b"a\n");
    let repo =
        native::discover(deep.parent().expect("a directory")).expect("the repository is found");
    assert_eq!(repo.kind(), fixture.kind());
    assert_eq!(
        repo.root(),
        Utf8PathBuf::from_path_buf(dunce::canonicalize(fixture.root()).expect("the root exists"))
            .expect("UTF-8")
    );
}

fn a_missing_path_or_a_directory_is_none(fixture: &dyn Fixture) {
    fixture.commit("one", &[("src/a.txt", b"a\n")]);
    let repo = fixture.open();
    let latest = fixture.rev(0);
    assert_eq!(read(repo.as_ref(), "missing.txt", &latest), None);
    assert_eq!(read(repo.as_ref(), "src/missing.txt", &latest), None);
    assert_eq!(read(repo.as_ref(), "src", &latest), None);
}

fn binary_bytes_come_back_unchanged(fixture: &dyn Fixture) {
    let bytes: &[u8] = &[0, 0xff, b'\r', b'\n', 0x80, 0];
    fixture.commit("one", &[("blob.bin", bytes)]);
    assert_eq!(read(fixture.open().as_ref(), "blob.bin", &fixture.rev(0)).as_deref(), Some(bytes));
}

fn a_renamed_file_is_found_only_under_its_name_at_each_revision(fixture: &dyn Fixture) {
    fixture.commit("one", &[("old.txt", b"same\n")]);
    fixture.commit("rename", &[("new.txt", b"same\n")]);
    let repo = fixture.open();
    let (latest, previous) = (fixture.rev(0), fixture.rev(1));
    assert_eq!(read(repo.as_ref(), "new.txt", &latest).as_deref(), Some(&b"same\n"[..]));
    assert_eq!(read(repo.as_ref(), "old.txt", &latest), None);
    assert_eq!(read(repo.as_ref(), "new.txt", &previous), None);
    assert_eq!(read(repo.as_ref(), "old.txt", &previous).as_deref(), Some(&b"same\n"[..]));
}

fn the_parent_holds_the_last_commit_and_is_titled_by_the_vcs(fixture: &dyn Fixture) {
    fixture.commit("first", &[("a.txt", b"one\n")]);
    let title = fixture.commit("second", &[("a.txt", b"two\n")]);
    let repo = fixture.open();
    let parent = repo.default_parent(Utf8Path::new("a.txt")).expect("the parent is found");
    assert_eq!(parent.term.title().as_deref(), Some(title.as_str()));
    assert_eq!(read(repo.as_ref(), "a.txt", &parent.rev).as_deref(), Some(&b"two\n"[..]));
}

fn an_unknown_revision_is_named(fixture: &dyn Fixture) {
    fixture.commit("one", &[("a.txt", b"a\n")]);
    let nope = RevSpec::Expr("nope".to_owned());
    match fixture.open().file_at(Utf8Path::new("a.txt"), &nope) {
        Err(VcsError::UnknownRevision(rev)) => assert_eq!(rev, "nope"),
        other => panic!("expected UnknownRevision, got {other:?}"),
    }
}

fn a_commit_reads_by_its_id_alone(fixture: &dyn Fixture) {
    let (first, _) = fixture.commit_ids("one", &[("a.txt", b"one\n")]);
    let (second, _) = fixture.commit_ids("two", &[("a.txt", b"two\n")]);
    let repo = fixture.open();
    let at =
        |id: &str| read(repo.as_ref(), "a.txt", &RevSpec::Commit(CommitId::new(id.to_owned())));
    assert_eq!(at(&first).as_deref(), Some(&b"one\n"[..]));
    assert_eq!(at(&second).as_deref(), Some(&b"two\n"[..]));
    // A revision expression or a prefix is no commit ID, though the VCS would resolve it.
    for id in [MISSING_COMMIT, &fixture.expr(0), "HEAD", "@", &first[..SHORT_ID]] {
        let rev = RevSpec::Commit(CommitId::new(id.to_owned()));
        match repo.file_at(Utf8Path::new("a.txt"), &rev) {
            Err(VcsError::UnknownRevision(named)) => assert_eq!(named, id),
            other => panic!("expected UnknownRevision for {id}, got {other:?}"),
        }
    }
}

fn a_path_outside_the_repository_is_refused(fixture: &dyn Fixture) {
    fixture.commit("one", &[("a.txt", b"a\n")]);
    let repo = fixture.open();
    let latest = commit_at(repo.as_ref(), fixture, 0);
    for outside in ["../a.txt", "src/../../a.txt", "src/../a.txt", "./a.txt", "/a.txt"] {
        let path = Utf8Path::new(outside);
        let refused = |result: Result<(), VcsError>, call: &str| match result {
            Err(VcsError::OutsideRepository(named)) => assert_eq!(named, outside, "{call}"),
            other => panic!("{call} of {outside}: expected OutsideRepository, got {other:?}"),
        };
        refused(repo.file_at(path, &fixture.rev(0)).map(drop), "file_at");
        refused(repo.annotate(path, &latest).map(drop), "annotate");
        refused(repo.read_conflict(path).map(drop), "read_conflict");
        refused(repo.recorded(path).map(drop), "recorded");
        refused(repo.last_changes(path).map(drop), "last_changes");
    }
}

fn a_path_is_read_by_its_components(fixture: &dyn Fixture) {
    fixture.commit("one", &[("src/a.txt", b"a\n")]);
    let repo = fixture.open();
    let latest = fixture.rev(0);
    for path in ["src/a.txt", "src/./a.txt", "src//a.txt"] {
        assert_eq!(read(repo.as_ref(), path, &latest).as_deref(), Some(&b"a\n"[..]), "{path}");
    }
    for root in [".", ""] {
        assert_eq!(read(repo.as_ref(), root, &latest), None, "{root:?}");
    }
}

fn a_new_repository_has_no_conflicts_and_an_empty_parent(fixture: &dyn Fixture) {
    let repo = fixture.open();
    assert_eq!(repo.conflicts().expect("the conflicts"), [] as [&str; 0]);
    let parent = repo.default_parent(Utf8Path::new("a.txt")).expect("the parent");
    assert_eq!(read(repo.as_ref(), "a.txt", &parent.rev), None);
}

/// The full ID of the commit `fixture.expr(back)` names.
fn commit_at(repo: &dyn Repository, fixture: &dyn Fixture, back: usize) -> CommitId {
    let commits = repo.commits(&fixture.expr(back)).expect("the revision resolves");
    let [commit] = <[CommitId; 1]>::try_from(commits).expect("the revision names one commit");
    commit
}

/// `path` annotated at the commit `back` generations before the latest.
fn annotate(fixture: &dyn Fixture, path: &str, back: usize) -> Option<Annotation> {
    let repo = fixture.open();
    let commit = commit_at(repo.as_ref(), fixture, back);
    repo.annotate(Utf8Path::new(path), &commit).expect("the annotation succeeds")
}

/// Each run's lines and the summary of its commit.
fn runs(annotation: &Annotation) -> Vec<(std::ops::Range<usize>, &str)> {
    annotation
        .runs
        .iter()
        .map(|run| {
            let summary = annotation.origins[run.origin].change.summary.as_deref();
            (run.lines.clone(), summary.expect("every fixture commit has a summary"))
        })
        .collect()
}

fn each_line_names_the_last_commit_that_changed_it(fixture: &dyn Fixture) {
    fixture.commit("one", &[("a.txt", b"a\nb\nc\n")]);
    fixture.commit("two", &[("a.txt", b"a\nB\nc\nd\n")]);
    fixture.commit("three", &[("a.txt", b"a\nB!\nc\nd\n")]);
    let annotation = annotate(fixture, "a.txt", 0).expect("the file exists");
    assert_eq!(runs(&annotation), [(0..1, "one"), (1..2, "three"), (2..3, "one"), (3..4, "two")]);
    assert_eq!(annotation.origins.len(), 3);
}

fn an_earlier_revision_is_annotated_as_it_was(fixture: &dyn Fixture) {
    fixture.commit("one", &[("a.txt", b"a\nb\n")]);
    fixture.commit("two", &[("a.txt", b"a\nB\n")]);
    let annotation = annotate(fixture, "a.txt", 1).expect("the file exists");
    assert_eq!(runs(&annotation), [(0..2, "one")]);
}

fn a_merge_names_the_commit_on_each_parent(fixture: &dyn Fixture) {
    fixture.fork_and_merge("a.txt", [b"a\nb\nc\n", b"A\nb\nc\n", b"a\nb\nC\n", b"A\nb\nC\n"]);
    let annotation = annotate(fixture, "a.txt", 0).expect("the file exists");
    assert_eq!(runs(&annotation), [(0..1, "left"), (1..2, "one"), (2..3, "right")]);
}

fn an_origin_holds_the_commit_change_author_and_time(fixture: &dyn Fixture) {
    let (commit, change_id) = fixture.commit_ids("one", &[("a.txt", b"a\n")]);
    let annotation = annotate(fixture, "a.txt", 0).expect("the file exists");
    let [origin] = annotation.origins.as_slice() else {
        panic!("one commit, got {:?}", annotation.origins);
    };
    let min_short = match fixture.kind() {
        RepoKind::Git => GIT_SHORT_ID,
        RepoKind::Jj => SHORT_ID,
    };
    assert!(
        origin.change.commit.len() >= min_short && commit.starts_with(&origin.change.commit),
        "{} shortens {commit}",
        origin.change.commit
    );
    assert_eq!(origin.change.change_id, change_id);
    assert_eq!(origin.change.summary.as_deref(), Some("one"));
    assert_eq!(origin.author, "triad");
    assert_eq!(origin.time, fixture.time());
}

fn annotating_a_missing_path_or_an_unknown_revision(fixture: &dyn Fixture) {
    fixture.commit("one", &[("src/a.txt", b"a\n")]);
    assert_eq!(annotate(fixture, "missing.txt", 0), None);
    assert_eq!(annotate(fixture, "src", 0), None);
    let repo = fixture.open();
    // A revision expression is no commit ID, though the VCS would resolve it.
    for id in [MISSING_COMMIT, &fixture.expr(0), "HEAD", "@", "nope"] {
        match repo.annotate(Utf8Path::new("src/a.txt"), &CommitId::new(id.to_owned())) {
            Err(VcsError::UnknownRevision(rev)) => assert_eq!(rev, id),
            other => panic!("expected UnknownRevision for {id}, got {other:?}"),
        }
    }
}

fn an_empty_file_has_no_runs(fixture: &dyn Fixture) {
    fixture.commit("one", &[("empty.txt", b"")]);
    let annotation = annotate(fixture, "empty.txt", 0).expect("the file exists");
    assert_eq!(annotation, Annotation::default());
}

/// A full commit ID, in hex, that no fixture holds.
const MISSING_COMMIT: &str = "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef";

fn a_commit_is_described_by_its_change_author_and_time(fixture: &dyn Fixture) {
    let (first, first_change) = fixture.commit_ids("one", &[("a.txt", b"a\n")]);
    let (second, second_change) = fixture.commit_ids("two\n\nbody", &[("a.txt", b"b\n")]);
    let repo = fixture.open();
    for (commit, change_id, summary, description) in
        [(&first, first_change, "one", "one"), (&second, second_change, "two", "two\n\nbody")]
    {
        let origin = repo.describe(&CommitId::new(commit.clone())).expect("the commit exists");
        let min_short = match fixture.kind() {
            RepoKind::Git => GIT_SHORT_ID,
            RepoKind::Jj => SHORT_ID,
        };
        assert!(
            origin.change.commit.len() >= min_short && commit.starts_with(&origin.change.commit),
            "{} shortens {commit}",
            origin.change.commit
        );
        assert_eq!(origin.change.change_id, change_id);
        assert_eq!(origin.change.summary.as_deref(), Some(summary));
        assert_eq!(origin.description.trim_end(), description);
        assert_eq!(origin.author, "triad");
        assert_eq!(origin.time, fixture.time());
    }
}

fn describing_a_missing_commit_names_it(fixture: &dyn Fixture) {
    fixture.commit("one", &[("a.txt", b"a\n")]);
    let repo = fixture.open();
    // A revision expression is no commit ID, though the VCS would resolve it.
    for id in [MISSING_COMMIT, &fixture.expr(0), "HEAD", "@"] {
        match repo.describe(&CommitId::new(id.to_owned())) {
            Err(VcsError::UnknownRevision(rev)) => assert_eq!(rev, id),
            other => panic!("expected UnknownRevision for {id}, got {other:?}"),
        }
    }
}

fn a_revision_names_its_commits_by_full_id(fixture: &dyn Fixture) {
    let (first, _) = fixture.commit_ids("one", &[("a.txt", b"a\n")]);
    let (second, _) = fixture.commit_ids("two", &[("a.txt", b"b\n")]);
    let repo = fixture.open();
    assert_eq!(repo.commits(&fixture.expr(0)).expect("latest"), [CommitId::new(second)]);
    assert_eq!(repo.commits(&fixture.expr(1)).expect("previous"), [CommitId::new(first.clone())]);
    assert_eq!(repo.commits(&first).expect("a full ID"), [CommitId::new(first)]);
    match repo.commits("nope") {
        Err(VcsError::UnknownRevision(rev)) => assert_eq!(rev, "nope"),
        other => panic!("expected UnknownRevision, got {other:?}"),
    }
}

/// The full IDs of the commits that last changed `path`, sorted.
fn last_changes(fixture: &dyn Fixture, path: &str) -> Vec<String> {
    let changes = fixture.open().last_changes(Utf8Path::new(path)).expect("the history is read");
    sorted(changes.into_iter().map(CommitId::into_string))
}

fn sorted(ids: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut ids: Vec<String> = ids.into_iter().collect();
    ids.sort();
    ids
}

fn the_last_change_skips_commits_that_leave_the_file(fixture: &dyn Fixture) {
    fixture.commit("one", &[("src/a.txt", b"1\n")]);
    let (two, _) = fixture.commit_ids("two", &[("src/a.txt", b"2\n")]);
    fixture.commit("three", &[("src/a.txt", b"2\n"), ("src/b.txt", b"b\n")]);
    assert_eq!(last_changes(fixture, "src/a.txt"), [two]);
}

fn the_last_change_skips_the_working_copy(fixture: &dyn Fixture) {
    fixture.change_on_disk(&[("a.txt", b"1\n")], &[("a.txt", b"2\n")], &[("a.txt", b"2\n")]);
    let one = commit_at(fixture.open().as_ref(), fixture, 0).into_string();
    assert_eq!(last_changes(fixture, "a.txt"), [one]);
}

fn a_deletion_is_the_last_change(fixture: &dyn Fixture) {
    fixture.commit("one", &[("a.txt", b"1\n"), ("b.txt", b"b\n")]);
    let (two, _) = fixture.commit_ids("two", &[("b.txt", b"b\n")]);
    fixture.commit("three", &[("b.txt", b"b2\n")]);
    assert_eq!(last_changes(fixture, "a.txt"), [two]);
}

fn a_file_no_commit_holds_has_no_last_change(fixture: &dyn Fixture) {
    assert_eq!(last_changes(fixture, "a.txt"), [""; 0], "before the first commit");
    fixture.commit("one", &[("b.txt", b"b\n")]);
    assert_eq!(last_changes(fixture, "a.txt"), [""; 0]);
}

fn the_last_change_is_on_the_one_branch_that_changed_the_file(fixture: &dyn Fixture) {
    let [_, left, _] = fixture.fork_and_merge("a.txt", [b"1\n", b"left\n", b"1\n", b"left\n"]);
    assert_eq!(last_changes(fixture, "a.txt"), [left]);
}

fn a_change_before_a_fork_is_the_last_one(fixture: &dyn Fixture) {
    let [one, ..] = fixture.fork_and_merge("a.txt", [b"1\n"; 4]);
    assert_eq!(last_changes(fixture, "a.txt"), [one]);
}

fn parallel_branches_each_give_their_last_change(fixture: &dyn Fixture) {
    let terms: [&[u8]; 4] = [b"1\n2\n3\n", b"L\n2\n3\n", b"1\n2\nR\n", b"L\n2\nR\n"];
    let [_, left, right] = fixture.fork_and_merge("a.txt", terms);
    assert_eq!(last_changes(fixture, "a.txt"), sorted([left, right]));
    let (later, _) = fixture.commit_ids("later", &[("a.txt", b"later\n")]);
    assert_eq!(last_changes(fixture, "a.txt"), [later]);
}

fn a_merge_that_edits_the_file_is_the_last_change(fixture: &dyn Fixture) {
    fixture.fork_and_merge("a.txt", [b"1\n", b"left\n", b"1\n", b"edited\n"]);
    let merge = commit_at(fixture.open().as_ref(), fixture, 0).into_string();
    assert_eq!(last_changes(fixture, "a.txt"), [merge]);
}

fn the_merge_base_is_where_two_lines_fork(fixture: &dyn Fixture) {
    let [one, left, right] =
        fixture.fork_and_merge("a.txt", [b"a\nb\nc\n", b"A\nb\nc\n", b"a\nb\nC\n", b"A\nb\nC\n"]);
    let repo = fixture.open();
    let base = |a: &str, b: &str| {
        repo.merge_base(&CommitId::new(a.to_owned()), &CommitId::new(b.to_owned()))
            .expect("the merge base is found")
            .map(CommitId::into_string)
    };
    assert_eq!(base(&left, &right), Some(one.clone()));
    assert_eq!(base(&right, &left), Some(one.clone()));
    assert_eq!(base(&one, &left), Some(one.clone()), "an ancestor is the base");
    assert_eq!(base(&left, &left), Some(left.clone()));
    let left = CommitId::new(left);
    for id in [MISSING_COMMIT, &fixture.expr(0), "nope"] {
        let named = CommitId::new(id.to_owned());
        for (one, two) in [(&left, &named), (&named, &left)] {
            match repo.merge_base(one, two) {
                Err(VcsError::UnknownRevision(rev)) => assert_eq!(rev, id),
                other => panic!("expected UnknownRevision for {id}, got {other:?}"),
            }
        }
    }
}

fn a_criss_cross_has_no_single_merge_base(fixture: &dyn Fixture) {
    let [b1, c1, b2, c2] = fixture.criss_cross().map(CommitId::new);
    let repo = fixture.open();
    assert_eq!(repo.merge_base(&b2, &c2).expect("the bases are found"), None);
    assert_eq!(
        repo.merge_base(&b1, &c2).expect("the base is found"),
        Some(b1.clone()),
        "b1 is an ancestor of c2"
    );
    assert_eq!(repo.merge_base(&c1, &b2).expect("the base is found"), Some(c1.clone()));
}

fn a_commit_names_its_parents_in_order(fixture: &dyn Fixture) {
    let [b1, c1, b2, c2] = fixture.criss_cross().map(CommitId::new);
    let repo = fixture.open();
    let parents = |id: &CommitId| repo.parents(id).expect("the parents are read");
    assert_eq!(parents(&b2), [b1.clone(), c1.clone()]);
    assert_eq!(parents(&c2), [c1.clone(), b1.clone()], "the first parent comes first");
    assert_eq!(parents(&b1), parents(&c1));
    let missing = CommitId::new(MISSING_COMMIT.to_owned());
    match repo.parents(&missing) {
        Err(VcsError::UnknownRevision(rev)) => assert_eq!(rev, MISSING_COMMIT),
        other => panic!("expected UnknownRevision, got {other:?}"),
    }
}

fn conflicts(repo: &dyn Repository) -> Vec<String> {
    repo.conflicts().expect("the conflicts are read").into_iter().map(String::from).collect()
}

const BASE: &[u8] = b"a\n";
const LEFT: &[u8] = b"left\n";
const RIGHT: &[u8] = b"right\n";
/// A file both sides changed.
const BOTH_CHANGED: [Option<Entry>; 3] =
    [Some(Entry::File(BASE)), Some(Entry::File(LEFT)), Some(Entry::File(RIGHT))];

/// Plain files for the terms present.
fn files(terms: [Option<&[u8]>; 3]) -> [Option<Entry<'_>>; 3] {
    terms.map(|bytes| bytes.map(Entry::File))
}

fn a_clean_working_copy_has_no_conflicts(fixture: &dyn Fixture) {
    fixture.commit("one", &[("a.txt", BASE)]);
    assert_eq!(conflicts(fixture.open().as_ref()), Vec::<String>::new());
}

fn a_conflicted_file_among_clean_ones_is_listed(fixture: &dyn Fixture) {
    fixture.stop_on_conflicts(&[("clean.txt", b"c\n")], &[("a.txt", BOTH_CHANGED)]);
    assert_eq!(conflicts(fixture.open().as_ref()), ["a.txt"]);
}

fn conflicts_come_in_path_order(fixture: &dyn Fixture) {
    fixture.stop_on_conflicts(
        &[],
        &[
            ("z.txt", BOTH_CHANGED),
            ("a.txt", BOTH_CHANGED),
            ("dir/sub/c.txt", BOTH_CHANGED),
            ("a/b.txt", BOTH_CHANGED),
        ],
    );
    // Component by component: the directory `a` sorts before the file `a.txt`.
    assert_eq!(conflicts(fixture.open().as_ref()), ["a/b.txt", "a.txt", "dir/sub/c.txt", "z.txt"]);
}

fn a_file_deleted_on_one_side_and_changed_on_the_other_is_listed(fixture: &dyn Fixture) {
    fixture.stop_on_conflicts(
        &[],
        &[
            ("left-changed.txt", files([Some(BASE), Some(LEFT), None])),
            ("right-changed.txt", files([Some(BASE), None, Some(RIGHT)])),
        ],
    );
    assert_eq!(conflicts(fixture.open().as_ref()), ["left-changed.txt", "right-changed.txt"]);
}

fn a_file_added_on_both_sides_is_listed(fixture: &dyn Fixture) {
    fixture.stop_on_conflicts(
        &[("clean.txt", BASE)],
        &[("new.txt", files([None, Some(LEFT), Some(RIGHT)]))],
    );
    assert_eq!(conflicts(fixture.open().as_ref()), ["new.txt"]);
}

/// The bases' and the sides' contents of the conflict at `path`, if any.
fn read_contents(
    repo: &dyn Repository,
    path: &str,
) -> Option<(Vec<TermContent>, Vec<TermContent>)> {
    let conflict = repo.read_conflict(Utf8Path::new(path)).expect("the conflict is read")?;
    assert_eq!(conflict.path, path);
    let contents = |terms: Vec<vcs::ConflictTerm>| terms.into_iter().map(|t| t.content).collect();
    Some((contents(conflict.bases), contents(conflict.sides)))
}

fn file(bytes: &[u8]) -> TermContent {
    TermContent::File { bytes: bytes.to_vec(), executable: false }
}

fn a_conflict_reads_its_base_and_both_sides(fixture: &dyn Fixture) {
    fixture.stop_on_conflicts(&[("clean.txt", b"c\n")], &[("a.txt", BOTH_CHANGED)]);
    assert_eq!(
        read_contents(fixture.open().as_ref(), "a.txt"),
        Some((vec![file(BASE)], vec![file(LEFT), file(RIGHT)]))
    );
}

fn a_file_added_on_both_sides_has_an_absent_base(fixture: &dyn Fixture) {
    fixture.stop_on_conflicts(&[], &[("new.txt", files([None, Some(LEFT), Some(RIGHT)]))]);
    assert_eq!(
        read_contents(fixture.open().as_ref(), "new.txt"),
        Some((vec![TermContent::Absent], vec![file(LEFT), file(RIGHT)]))
    );
}

fn a_side_that_deleted_the_file_is_absent(fixture: &dyn Fixture) {
    fixture.stop_on_conflicts(
        &[],
        &[
            ("left-changed.txt", files([Some(BASE), Some(LEFT), None])),
            ("dir/right-changed.txt", files([Some(BASE), None, Some(RIGHT)])),
        ],
    );
    let repo = fixture.open();
    assert_eq!(
        read_contents(repo.as_ref(), "left-changed.txt"),
        Some((vec![file(BASE)], vec![file(LEFT), TermContent::Absent]))
    );
    assert_eq!(
        read_contents(repo.as_ref(), "dir/right-changed.txt"),
        Some((vec![file(BASE)], vec![TermContent::Absent, file(RIGHT)]))
    );
}

fn executable(bytes: &[u8]) -> TermContent {
    TermContent::File { bytes: bytes.to_vec(), executable: true }
}

fn each_term_reads_its_own_executable_bit(fixture: &dyn Fixture) {
    fixture.stop_on_conflicts(
        &[],
        &[
            (
                "made-executable.sh",
                [Some(Entry::File(BASE)), Some(Entry::Executable(LEFT)), Some(Entry::File(RIGHT))],
            ),
            (
                "made-plain.sh",
                [
                    Some(Entry::Executable(BASE)),
                    Some(Entry::Executable(LEFT)),
                    Some(Entry::File(RIGHT)),
                ],
            ),
        ],
    );
    let repo = fixture.open();
    assert_eq!(
        read_contents(repo.as_ref(), "made-executable.sh"),
        Some((vec![file(BASE)], vec![executable(LEFT), file(RIGHT)]))
    );
    assert_eq!(
        read_contents(repo.as_ref(), "made-plain.sh"),
        Some((vec![executable(BASE)], vec![executable(LEFT), file(RIGHT)]))
    );
}

fn a_symlink_or_submodule_term_is_another_kind(fixture: &dyn Fixture) {
    use vcs::EntryKind::{Submodule, Symlink};
    fixture.stop_on_conflicts(
        &[],
        &[
            (
                "now-link",
                [Some(Entry::File(BASE)), Some(Entry::Symlink("target")), Some(Entry::File(RIGHT))],
            ),
            (
                "was-link",
                [Some(Entry::Symlink("target")), Some(Entry::File(LEFT)), Some(Entry::File(RIGHT))],
            ),
            ("sub", [None, Some(Entry::File(LEFT)), Some(Entry::Submodule)]),
        ],
    );
    let repo = fixture.open();
    assert_eq!(conflicts(repo.as_ref()), ["now-link", "sub", "was-link"]);
    assert_eq!(
        read_contents(repo.as_ref(), "now-link"),
        Some((vec![file(BASE)], vec![TermContent::Other(Symlink), file(RIGHT)]))
    );
    assert_eq!(
        read_contents(repo.as_ref(), "was-link"),
        Some((vec![TermContent::Other(Symlink)], vec![file(LEFT), file(RIGHT)]))
    );
    assert_eq!(
        read_contents(repo.as_ref(), "sub"),
        Some((vec![TermContent::Absent], vec![file(LEFT), TermContent::Other(Submodule)]))
    );
}

fn binary_terms_come_back_unchanged(fixture: &dyn Fixture) {
    let terms: [&[u8]; 3] = [b"\0base\xff", b"\0left\xfe", b"\0right\xfd"];
    fixture.stop_on_conflicts(&[], &[("a.bin", files(terms.map(Some)))]);
    assert_eq!(
        read_contents(fixture.open().as_ref(), "a.bin"),
        Some((vec![file(terms[0])], vec![file(terms[1]), file(terms[2])]))
    );
}

fn a_clean_or_missing_path_is_no_conflict(fixture: &dyn Fixture) {
    fixture.stop_on_conflicts(&[("clean.txt", b"c\n")], &[("a.txt", BOTH_CHANGED)]);
    let repo = fixture.open();
    assert_eq!(read_contents(repo.as_ref(), "clean.txt"), None);
    assert_eq!(read_contents(repo.as_ref(), "missing.txt"), None);
    assert_eq!(read_contents(repo.as_ref(), "dir/missing.txt"), None);
}

fn record(run: &mut RunRepository, path: &str, resolved: bool) {
    run.require_mut()
        .expect("the repository opens")
        .record_save(Utf8Path::new(path), resolved)
        .expect("the save is recorded");
}

fn a_resolved_save_clears_its_conflict_and_leaves_the_others(fixture: &dyn Fixture) {
    fixture.stop_on_disk(
        &[("clean.txt", b"c\n")],
        &[("a.txt", BOTH_CHANGED), ("b.txt", BOTH_CHANGED)],
    );
    let mut run = fixture.open_run();
    run.require_mut().expect("the repository opens").snapshot().expect("the snapshot is taken");
    fixture.write("a.txt", b"merged\n");
    record(&mut run, "a.txt", true);
    assert_eq!(conflicts(fixture.open().as_ref()), ["b.txt"]);
    assert_eq!(read_contents(fixture.open().as_ref(), "a.txt"), None);
}

fn a_save_with_markers_leaves_its_conflict(fixture: &dyn Fixture) {
    fixture.stop_on_disk(&[], &[("a.txt", BOTH_CHANGED)]);
    let mut run = fixture.open_run();
    run.require_mut().expect("the repository opens").snapshot().expect("the snapshot is taken");
    let markers: &[u8] = match fixture.kind() {
        RepoKind::Git => b"<<<<<<< ours\nleft\n=======\nright\n>>>>>>> theirs\n",
        RepoKind::Jj => &std::fs::read(fixture.root().join("a.txt")).expect("a.txt reads"),
    };
    fixture.write("a.txt", markers);
    record(&mut run, "a.txt", false);
    assert_eq!(conflicts(fixture.open().as_ref()), ["a.txt"]);
    assert_eq!(
        read_contents(fixture.open().as_ref(), "a.txt"),
        Some((vec![file(BASE)], vec![file(LEFT), file(RIGHT)]))
    );
}

macro_rules! conformance {
    ($backend:ident, $fixture:expr, [$($check:ident),* $(,)?]) => {
        mod $backend {
            $(
                #[test]
                fn $check() {
                    super::$check(&$fixture as &dyn super::Fixture);
                }
            )*
        }
    };
}

macro_rules! suite {
    ($($backend:ident => $fixture:expr),* $(,)?) => {
        $(
            conformance!($backend, $fixture, [
                discovery_climbs_from_a_subdirectory,
                a_missing_path_or_a_directory_is_none,
                an_entry_names_its_kind_at_a_revision,
                an_entry_at_an_unknown_revision_or_outside_is_refused,
                binary_bytes_come_back_unchanged,
                a_renamed_file_is_found_only_under_its_name_at_each_revision,
                the_parent_holds_the_last_commit_and_is_titled_by_the_vcs,
                an_unknown_revision_is_named,
                a_commit_reads_by_its_id_alone,
                a_path_outside_the_repository_is_refused,
                a_path_is_read_by_its_components,
                a_new_repository_has_no_conflicts_and_an_empty_parent,
                each_line_names_the_last_commit_that_changed_it,
                an_earlier_revision_is_annotated_as_it_was,
                a_merge_names_the_commit_on_each_parent,
                an_origin_holds_the_commit_change_author_and_time,
                annotating_a_missing_path_or_an_unknown_revision,
                an_empty_file_has_no_runs,
                a_revision_names_its_commits_by_full_id,
                a_commit_is_described_by_its_change_author_and_time,
                describing_a_missing_commit_names_it,
                the_last_change_skips_commits_that_leave_the_file,
                the_last_change_skips_the_working_copy,
                a_deletion_is_the_last_change,
                a_file_no_commit_holds_has_no_last_change,
                the_last_change_is_on_the_one_branch_that_changed_the_file,
                a_change_before_a_fork_is_the_last_one,
                parallel_branches_each_give_their_last_change,
                a_merge_that_edits_the_file_is_the_last_change,
                the_merge_base_is_where_two_lines_fork,
                a_criss_cross_has_no_single_merge_base,
                a_commit_names_its_parents_in_order,
                a_clean_working_copy_has_no_conflicts,
                a_conflicted_file_among_clean_ones_is_listed,
                conflicts_come_in_path_order,
                a_file_deleted_on_one_side_and_changed_on_the_other_is_listed,
                a_file_added_on_both_sides_is_listed,
                a_conflict_reads_its_base_and_both_sides,
                a_file_added_on_both_sides_has_an_absent_base,
                a_side_that_deleted_the_file_is_absent,
                each_term_reads_its_own_executable_bit,
                a_symlink_or_submodule_term_is_another_kind,
                binary_terms_come_back_unchanged,
                a_clean_or_missing_path_is_no_conflict,
                a_resolved_save_clears_its_conflict_and_leaves_the_others,
                a_save_with_markers_leaves_its_conflict,
                the_changed_paths_are_the_files_the_working_copy_changed,
                a_staged_change_counts_as_a_change,
                a_renamed_file_lists_both_paths,
                a_clean_working_copy_has_no_changed_paths,
                changed_paths_come_in_path_order,
                changed_paths_compare_with_any_revision,
                an_untracked_file_is_listed_only_where_the_vcs_tracks_it,
                changed_paths_name_an_unknown_revision,
                changed_paths_against_the_index_leave_out_staged_changes,
                a_tree_reads_its_revision_as_it_was_when_taken,
                a_tree_at_an_unknown_revision_is_refused,
                the_empty_tree_holds_nothing_and_every_file_differs_from_it,
                a_pinned_revision_keeps_its_commit_when_the_revision_moves,
                pinning_an_unknown_revision_names_it,
                the_default_base_is_the_working_copy_s_parent_by_its_name,
                a_new_repository_s_default_base_holds_no_file,
                the_working_tree_is_the_vcs_s_own_record_of_the_working_copy,
            ]);
        )*
    };
}

suite! {
    git => vcs_git::testing::Fixture::new(),
    jj_colocated => vcs_jj::testing::Fixture::colocated(),
    jj_internal => vcs_jj::testing::Fixture::internal(),
}

// jj's simple store is experimental and outside the layouts triad supports (spec §8.8): a few
// checks confirm that discovery, reading, annotation, conflicts and saves reach it.
conformance!(
    jj_simple,
    vcs_jj::testing::Fixture::simple(),
    [
        discovery_climbs_from_a_subdirectory,
        the_parent_holds_the_last_commit_and_is_titled_by_the_vcs,
        each_line_names_the_last_commit_that_changed_it,
        a_conflict_reads_its_base_and_both_sides,
        a_resolved_save_clears_its_conflict_and_leaves_the_others,
        the_changed_paths_are_the_files_the_working_copy_changed,
    ]
);
