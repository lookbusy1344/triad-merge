//! `JjRepository` on repositories built in temporary directories through jj-lib (DESIGN.md §A7.1).
#![expect(
    clippy::expect_used,
    reason = "test support: a failed setup fails the test, named by its message"
)]
#![expect(clippy::panic, reason = "test helpers outside `#[test]` panic on a failed check")]

#[path = "jj/absorb.rs"]
mod absorb;
#[path = "jj/absorb_edges.rs"]
mod absorb_edges;
#[path = "jj/converge.rs"]
mod converge;
#[path = "jj/describe.rs"]
mod describe;
#[path = "jj/divergence.rs"]
mod divergence;
#[path = "jj/evolog.rs"]
mod evolog;
#[path = "jj/history.rs"]
mod history;
#[path = "jj/interdiff.rs"]
mod interdiff;
#[path = "jj/interdiff_oracle.rs"]
mod interdiff_oracle;
#[path = "jj/oracle.rs"]
mod oracle;
#[path = "jj/parts.rs"]
mod parts;
#[path = "jj/prefix.rs"]
mod prefix;
#[path = "jj/snapshot.rs"]
mod snapshot;
#[path = "jj/split.rs"]
mod split;
#[path = "jj/stack.rs"]
mod stack;
#[path = "jj/write_queue.rs"]
mod write_queue;

use camino::{Utf8Path, Utf8PathBuf};
use vcs::testing::Entry;
use vcs::{Parent, RepoKind, Repository, RevSpec, TermContent, VcsError};
use vcs_jj::config::ConfigEnv;
use vcs_jj::testing::{Committed, DEFAULT_STORE, Fixture, Store};
use vcs_jj::{Access, JjRepository};

/// jj's root commit: all-zero commit ID, all-`z` change ID.
const ROOT_COMMIT: &str = "00000000";
const ROOT_CHANGE: &str = "zzzzzzzz";
/// jj shows IDs with at least this many characters.
const MIN_SHORT_ID: usize = 8;

fn rev(expr: &str) -> RevSpec {
    RevSpec::Expr(expr.to_owned())
}

fn read(repo: &JjRepository, path: &str, expr: &str) -> Option<Vec<u8>> {
    repo.file_at(Utf8Path::new(path), &rev(expr)).expect("the read succeeds")
}

fn read_err(repo: &JjRepository, path: &str, spec: &RevSpec) -> VcsError {
    match repo.file_at(Utf8Path::new(path), spec) {
        Err(error) => error,
        Ok(bytes) => panic!("expected an error, read {bytes:?}"),
    }
}

#[test]
fn a_store_file_past_the_read_limit_is_refused() {
    const MIB: usize = 1024 * 1024;
    let fixture = Fixture::new();
    let (at, past) = (vec![b'a'; MIB], vec![b'a'; MIB + 1]);
    fixture.commit("one", &[("at.txt", &at), ("past.txt", &past)]);
    let limit = merge_content::ByteLimit::from_mib(1).expect("1 MiB is a limit");
    let repo = fixture.open().with_limit(limit);
    assert_eq!(read(&repo, "at.txt", "@-").map(|bytes| bytes.len()), Some(MIB));
    match read_err(&repo, "past.txt", &rev("@-")) {
        VcsError::Limit(error) => {
            assert_eq!(error, merge_content::LimitError { actual: 1_048_577, limit: 1_048_576 });
        }
        other => panic!("expected a limit error, got {other:?}"),
    }
}

/// `data` as a zlib stream of one stored deflate block, as RFC 1950 and 1951 lay it out.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    /// Deflate without compression, the smallest window.
    const CMF: u8 = 0x78;
    /// Makes `CMF * 256 + FLG` a multiple of 31, with no dictionary.
    const FLG: u8 = 0x01;
    /// BFINAL set, BTYPE 00: the last block, stored.
    const LAST_STORED: u8 = 0x01;
    const ADLER_MOD: u32 = 65_521;
    let len = u16::try_from(data.len()).expect("one stored block holds at most 65535 bytes");
    let (a, b) = data.iter().fold((1_u32, 0_u32), |(a, b), &byte| {
        let a = (a + u32::from(byte)) % ADLER_MOD;
        (a, (b + a) % ADLER_MOD)
    });
    [&[CMF, FLG, LAST_STORED][..], &len.to_le_bytes(), &(!len).to_le_bytes(), data]
        .concat()
        .into_iter()
        .chain(((b << 16) | a).to_be_bytes())
        .collect()
}

/// Replace the loose object that holds `content` in the git store at `git_dir` with one
/// whose header is `header`, followed by `content`.
fn rewrite_loose(git_dir: &Utf8Path, content: &[u8], header: &str) {
    let id = gix::open(git_dir)
        .expect("jj's git store opens")
        .write_blob(content)
        .expect("the blob is in the store")
        .detach()
        .to_hex()
        .to_string();
    let object = git_dir.join("objects").join(&id[..2]).join(&id[2..]);
    let mut permissions = std::fs::metadata(&object).expect("loose").permissions();
    #[expect(clippy::permissions_set_readonly_false, reason = "a test owns the file")]
    permissions.set_readonly(false);
    std::fs::set_permissions(&object, permissions).expect("the object is writable");
    let loose = [header.as_bytes(), content].concat();
    std::fs::write(&object, zlib_stored(&loose)).expect("the object is rewritten");
}

/// A fixture of one layout, and its git store's directory under the root.
type Layout = (fn() -> Fixture, &'static str);

const GIT_DIRS: [Layout; 2] =
    [(Fixture::colocated, ".git"), (Fixture::internal, ".jj/repo/store/git")];

#[test]
fn a_store_file_past_the_read_limit_is_refused_by_its_header_before_it_is_read() {
    const MIB: u64 = 1024 * 1024;
    const CLAIMED: u64 = MIB + 1;
    const CONTENT: &[u8] = b"small\n";
    for (fixture, git_dir) in GIT_DIRS {
        let fixture = fixture();
        fixture.commit("one", &[("a.txt", CONTENT)]);
        let git_dir = fixture.root().join(git_dir);
        // The loose object's header claims more bytes than the limit and than it holds: a
        // read of the whole object fails as corrupt, a check of the header refuses it by size.
        rewrite_loose(&git_dir, CONTENT, &format!("blob {CLAIMED}\0"));
        let limit = merge_content::ByteLimit::from_mib(1).expect("1 MiB is a limit");
        match read_err(&fixture.open().with_limit(limit), "a.txt", &rev("@-")) {
            VcsError::Limit(error) => {
                assert_eq!(error, merge_content::LimitError { actual: CLAIMED, limit: MIB });
            }
            other => panic!("expected a limit error in {git_dir}, got {other:?}"),
        }
    }
}

#[test]
fn a_file_id_that_names_another_kind_of_object_is_refused() {
    const CONTENT: &[u8] = b"small\n";
    for (fixture, git_dir) in GIT_DIRS {
        let fixture = fixture();
        fixture.commit("one", &[("a.txt", CONTENT)]);
        let git_dir = fixture.root().join(git_dir);
        rewrite_loose(&git_dir, CONTENT, &format!("commit {}\0", CONTENT.len()));
        match read_err(&fixture.open(), "a.txt", &rev("@-")) {
            VcsError::Backend { context, .. } => assert_eq!(context, "reading a file", "{git_dir}"),
            other => panic!("expected a backend error in {git_dir}, got {other:?}"),
        }
    }
}

fn parent(fixture: &Fixture) -> Parent {
    fixture.open().default_parent(Utf8Path::new("a.txt")).expect("the parent is found")
}

fn assert_short(short: &str, full: &str) {
    assert!(
        full.starts_with(short) && short.len() >= MIN_SHORT_ID,
        "{short} is a prefix of {full} of at least {MIN_SHORT_ID} characters"
    );
}

#[test]
fn discovery_climbs_from_a_subdirectory() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"a\n")]);
    let sub = fixture.root().join("src/deep");
    std::fs::create_dir_all(&sub).expect("the directories are made");
    let repo = JjRepository::discover(&sub).expect("the repository is found");
    assert_eq!(repo.kind(), RepoKind::Jj);
    assert_eq!(read(&repo, "a.txt", "@-").as_deref(), Some(&b"a\n"[..]));
}

#[test]
fn the_root_is_the_workspace_root() {
    let fixture = Fixture::new();
    let sub = fixture.root().join("src");
    std::fs::create_dir_all(&sub).expect("the directory is made");
    let repo = JjRepository::discover(&sub).expect("the repository is found");
    // jj-lib gives the plain form, without Windows' verbatim `\\?\` prefix.
    assert_eq!(repo.root(), dunce::canonicalize(fixture.root()).expect("the fixture exists"));
}

#[test]
fn a_directory_outside_any_repository_is_named() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = Utf8PathBuf::from_path_buf(dir.path().to_path_buf()).expect("UTF-8");
    match JjRepository::discover(&path) {
        Err(VcsError::NotARepository(named)) => assert_eq!(named, path),
        Err(other) => panic!("expected NotARepository, got {other}"),
        Ok(_) => panic!("expected NotARepository, found a repository"),
    }
}

#[test]
fn a_plain_git_repository_is_not_a_jj_repository() {
    let git = vcs_git::testing::Fixture::new();
    git.commit("one", &[("a.txt", b"a\n")]);
    match JjRepository::discover(git.root()) {
        Err(VcsError::NotARepository(named)) => assert_eq!(named, git.root()),
        Err(other) => panic!("expected NotARepository, got {other}"),
        Ok(_) => panic!("expected NotARepository, found a jj repository"),
    }
}

/// Where `.jj` and `.git` sit in each layout, as `jj git init` and `jj git init --no-colocate`
/// make them: `(.git beside .jj, git store inside .jj)`.
fn layout(fixture: &Fixture) -> (bool, bool) {
    let root = fixture.root();
    (root.join(".git").is_dir(), root.join(".jj/repo/store/git").is_dir())
}

#[test]
fn a_colocated_fixture_has_git_beside_jj() {
    let fixture = Fixture::colocated();
    assert_eq!(fixture.store(), Store::Colocated);
    assert_eq!(layout(&fixture), (true, false));
}

#[test]
fn an_internal_fixture_keeps_git_inside_jj() {
    let fixture = Fixture::internal();
    assert_eq!(fixture.store(), Store::Internal);
    assert_eq!(layout(&fixture), (false, true));
}

#[test]
fn the_default_fixture_takes_jj_s_default_store() {
    let expected = match DEFAULT_STORE {
        Store::Colocated => (true, false),
        Store::Internal => (false, true),
        Store::Simple => (false, false),
    };
    let fixture = Fixture::new();
    assert_eq!(fixture.store(), DEFAULT_STORE);
    assert_eq!(layout(&fixture), expected);
    let parent = tempfile::tempdir().unwrap();
    let nested = Fixture::new_in(Utf8Path::from_path(parent.path()).unwrap());
    assert_eq!(nested.store(), DEFAULT_STORE);
    assert_eq!(layout(&nested), expected);
}

#[test]
fn an_internal_workspace_opens_as_jj() {
    let fixture = Fixture::internal();
    fixture.commit("one", &[("a.txt", b"a\n")]);
    let repo = fixture.open();
    assert_eq!(repo.kind(), RepoKind::Jj);
    assert_eq!(read(&repo, "a.txt", "@-").as_deref(), Some(&b"a\n"[..]));
}

#[test]
fn a_revision_gives_the_file_as_committed_then() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"one\n")]);
    fixture.commit("two", &[("a.txt", b"two\n")]);
    let repo = fixture.open();
    assert_eq!(read(&repo, "a.txt", "@-").as_deref(), Some(&b"two\n"[..]));
    assert_eq!(read(&repo, "a.txt", "@--").as_deref(), Some(&b"one\n"[..]));
}

#[test]
fn change_and_commit_id_prefixes_name_revisions() {
    let fixture = Fixture::new();
    let one = fixture.commit("one", &[("a.txt", b"one\n")]);
    fixture.commit("two", &[("a.txt", b"two\n")]);
    let repo = fixture.open();
    let change = &one.change_id[..MIN_SHORT_ID];
    let commit = &one.commit[..MIN_SHORT_ID];
    assert_eq!(read(&repo, "a.txt", change).as_deref(), Some(&b"one\n"[..]));
    assert_eq!(read(&repo, "a.txt", commit).as_deref(), Some(&b"one\n"[..]));
}

#[test]
fn a_nested_path_is_found() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("src/lib/a.rs", b"fn a() {}\n")]);
    assert_eq!(read(&fixture.open(), "src/lib/a.rs", "@-").as_deref(), Some(&b"fn a() {}\n"[..]));
}

#[test]
fn a_missing_path_or_a_directory_is_none() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("src/a.rs", b"a\n")]);
    let repo = fixture.open();
    assert_eq!(read(&repo, "b.rs", "@-"), None);
    assert_eq!(read(&repo, "src/b.rs", "@-"), None);
    assert_eq!(read(&repo, "src", "@-"), None);
    assert_eq!(read(&repo, "src/a.rs/deeper", "@-"), None);
}

#[test]
fn a_file_added_later_is_none_at_an_earlier_revision() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"a\n")]);
    fixture.commit("two", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    assert_eq!(read(&fixture.open(), "b.txt", "@--"), None);
}

#[test]
fn a_renamed_file_is_found_only_under_its_name_at_each_revision() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("old.txt", b"same\n")]);
    fixture.commit("rename", &[("new.txt", b"same\n")]);
    let repo = fixture.open();
    assert_eq!(read(&repo, "new.txt", "@-").as_deref(), Some(&b"same\n"[..]));
    assert_eq!(read(&repo, "old.txt", "@-"), None);
    assert_eq!(read(&repo, "new.txt", "@--"), None);
    assert_eq!(read(&repo, "old.txt", "@--").as_deref(), Some(&b"same\n"[..]));
}

#[test]
fn binary_bytes_come_back_unchanged() {
    let bytes: &[u8] = &[0, 0xff, b'\r', b'\n', 0x80, 0];
    let fixture = Fixture::new();
    fixture.commit("one", &[("blob.bin", bytes)]);
    assert_eq!(read(&fixture.open(), "blob.bin", "@-").as_deref(), Some(bytes));
}

#[test]
fn jj_has_no_index() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"a\n")]);
    match read_err(&fixture.open(), "a.txt", &RevSpec::Index) {
        VcsError::NoIndex(vcs) => assert_eq!(vcs, "jj"),
        other => panic!("expected NoIndex, got {other}"),
    }
}

#[test]
fn an_unknown_or_empty_revision_is_named() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"a\n")]);
    let repo = fixture.open();
    for expr in ["nope", "none()"] {
        match read_err(&repo, "a.txt", &rev(expr)) {
            VcsError::UnknownRevision(named) => assert_eq!(named, expr),
            other => panic!("{expr}: expected UnknownRevision, got {other}"),
        }
    }
}

#[test]
fn an_ambiguous_commit_prefix_is_named() {
    // 17 commits share 16 hex digits: two of them start with the same digit. Commits chain
    // without moving the working copy, one operation each, and stop at the first shared digit.
    const COMMITS: usize = 17;
    let fixture = Fixture::new();
    let mut firsts: Vec<char> = Vec::with_capacity(COMMITS);
    let mut parent: Option<Committed> = None;
    let mut shared = None;
    for n in 0..COMMITS {
        let parents: Vec<_> = parent.iter().collect();
        let committed =
            fixture.commit_on(&parents, &format!("c{n}"), &[("a.txt", n.to_string().as_bytes())]);
        let first = committed.commit.chars().next().expect("a commit ID in hex");
        if firsts.contains(&first) {
            shared = Some(first.to_string());
            break;
        }
        firsts.push(first);
        parent = Some(committed);
    }
    let shared = shared.expect("two commits share a first digit");
    match read_err(&fixture.open(), "a.txt", &rev(&shared)) {
        VcsError::AmbiguousRevision(named) => assert_eq!(named, shared),
        other => panic!("expected AmbiguousRevision, got {other}"),
    }
}

#[test]
fn a_malformed_revision_is_a_parse_error() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"a\n")]);
    match read_err(&fixture.open(), "a.txt", &rev("@-(")) {
        VcsError::Backend { context, .. } => assert_eq!(context, "parsing a revision"),
        other => panic!("expected a parse error, got {other}"),
    }
}

#[test]
fn a_path_leaving_the_repository_is_refused() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"a\n")]);
    match read_err(&fixture.open(), "../a.txt", &rev("@-")) {
        VcsError::OutsideRepository(path) => assert_eq!(path, "../a.txt"),
        other => panic!("expected OutsideRepository, got {other}"),
    }
}

#[test]
fn the_parent_is_at_minus_titled_by_change_and_summary() {
    let fixture = Fixture::new();
    fixture.commit("first", &[("a.txt", b"a\n")]);
    let second = fixture.commit("second change\n\nmore words\n", &[("a.txt", b"b\n")]);
    let parent = parent(&fixture);
    assert_eq!(parent.rev, rev("@-"));
    assert_eq!(parent.term.label, None);
    let change = parent.term.change.expect("@-'s commit");
    assert_short(&change.commit, &second.commit);
    assert_short(change.change_id.as_deref().expect("a change ID"), &second.change_id);
    assert_eq!(change.summary.as_deref(), Some("second change"));
}

#[test]
fn a_parent_without_a_first_line_has_no_summary() {
    for description in ["", "\nbody only\n"] {
        let fixture = Fixture::new();
        fixture.commit(description, &[("a.txt", b"a\n")]);
        let change = parent(&fixture).term.change.expect("@-'s commit");
        assert_eq!(change.summary, None, "{description:?}");
    }
}

#[test]
fn in_a_new_repository_the_parent_is_the_empty_root() {
    let fixture = Fixture::new();
    let parent = parent(&fixture);
    assert_eq!(parent.rev, rev("@-"));
    let change = parent.term.change.expect("the root commit");
    assert_eq!(change.commit, ROOT_COMMIT);
    assert_eq!(change.change_id.as_deref(), Some(ROOT_CHANGE));
    assert_eq!(change.summary, None);
    assert_eq!(read(&fixture.open(), "a.txt", "@-"), None);
}

#[test]
fn a_merge_reads_from_its_parents_merged_tree() {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let left = fixture.commit_on(&[&base], "left", &[("a.txt", b"left\n"), ("b.txt", b"b\n")]);
    let right = fixture.commit_on(&[&base], "right", &[("a.txt", b"a\n"), ("b.txt", b"right\n")]);
    fixture.check_out(&[&left, &right]);
    let repo = fixture.open();
    assert_eq!(read(&repo, "a.txt", "@-").as_deref(), Some(&b"left\n"[..]));
    assert_eq!(read(&repo, "b.txt", "@-").as_deref(), Some(&b"right\n"[..]));
    let parent = parent(&fixture);
    assert_eq!(parent.rev, rev("@-"));
    assert_eq!(parent.term.title(), None, "no single commit to name");
}

#[test]
fn a_conflict_between_merged_parents_is_named() {
    let fixture = Fixture::new();
    fixture.three_way("a.txt", [b"a\n", b"left\n", b"right\n"]);
    match read_err(&fixture.open(), "a.txt", &rev("@-")) {
        VcsError::Conflicted { path, rev } => {
            assert_eq!(path, "a.txt");
            assert_eq!(rev, "@-");
        }
        other => panic!("expected Conflicted, got {other}"),
    }
}

#[test]
fn a_forgotten_workspace_has_no_working_copy() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", b"a\n")]);
    fixture.forget_workspace();
    let canonical = |path: &Utf8Path| path.canonicalize_utf8().expect("the path exists");
    match JjRepository::discover(fixture.root()) {
        Err(VcsError::NoWorkingCopy(root)) => {
            assert_eq!(canonical(&root), canonical(fixture.root()));
        }
        Err(other) => panic!("expected NoWorkingCopy, got {other}"),
        Ok(_) => panic!("expected NoWorkingCopy, the repository opened"),
    }
}

/// What jj calls the operation that merges concurrent ones.
const MERGE_OF_OPERATIONS: &str = "reconcile divergent operations";

/// The user, the host and the commit identity of the jj config.
fn access() -> Access {
    let environment = [
        ("JJ_USER", "Merge User"),
        ("JJ_EMAIL", "merge@example.com"),
        ("JJ_OP_USERNAME", "merger"),
        ("JJ_OP_HOSTNAME", "merge-host"),
    ];
    let environment = environment.map(|(name, value)| (name.to_owned(), value.to_owned())).into();
    Access { config: Some(ConfigEnv { environment, ..ConfigEnv::default() }), ..Access::default() }
}

/// One operation gives `base` a new description, and the other adds `child` on the old `base`.
#[test]
fn concurrent_operations_merge_as_a_jj_command_merges_them() {
    for fixture in [Fixture::colocated(), Fixture::internal()] {
        let store = fixture.store();
        let base = fixture.commit("base", &[("a.txt", b"a\n")]);
        fixture.diverge_over(&base);
        let mut before = fixture.op_heads();
        assert_eq!(before.len(), 2, "{store:?}: the fixture diverged");

        JjRepository::discover_with(fixture.root(), access()).expect("the repository opens");

        let head = fixture.op_heads();
        assert_eq!(head.len(), 1, "{store:?}");
        let merged = fixture.last_operation();
        assert_eq!(merged.description, MERGE_OF_OPERATIONS, "{store:?}");
        assert_eq!(merged.user, "merger@merge-host", "{store:?}");
        before.sort_unstable();
        assert_eq!(merged.parents, before, "{store:?}");

        let commits = fixture.visible_commits();
        let named = |name: &str| {
            let mut found = commits.iter().filter(|commit| commit.description == name);
            (found.next().expect("the commit is visible"), found.count())
        };
        let ((described, 0), (child, 0)) = (named("described"), named("child")) else {
            panic!("{store:?}: a commit is divergent: {commits:?}");
        };
        assert_eq!(child.parents, [described.commit.commit.as_str()], "{store:?}");
        assert!(commits.iter().all(|commit| commit.description != "base"), "{store:?}");
        assert_eq!(fixture.committer(&child.commit), "merge@example.com", "{store:?}");

        JjRepository::discover_with(fixture.root(), access()).expect("the repository opens");
        assert_eq!(fixture.op_heads(), head, "{store:?}: a second open writes nothing");
    }
}

#[test]
fn a_refresh_merges_the_operations_since_the_open() {
    let fixture = Fixture::new();
    let base = fixture.commit("base", &[("a.txt", b"a\n")]);
    let mut repo =
        JjRepository::discover_with(fixture.root(), access()).expect("the repository opens");
    fixture.diverge_over(&base);
    repo.refresh().expect("the repository reads again");
    assert_eq!(fixture.op_heads().len(), 1);
    assert_eq!(fixture.last_operation().user, "merger@merge-host");
    let child = repo.commits(r#"description(substring:"child")"#).expect("the child is visible");
    assert_eq!(child.len(), 1);
}

/// A working copy that merges two parents whose `a.txt` conflict.
fn conflicted_merge() -> Fixture {
    conflicted_merge_of_sides().0
}

/// [`conflicted_merge`], with the full IDs of its parents.
fn conflicted_merge_of_sides() -> (Fixture, [String; 2]) {
    let fixture = Fixture::new();
    let [_, left, right] = fixture.three_way("a.txt", [b"a\n", b"left\n", b"right\n"]);
    (fixture, [left.commit, right.commit])
}

#[test]
fn annotating_a_conflicted_file_names_the_conflict() {
    let fixture = conflicted_merge();
    let repo = fixture.open();
    let working_copy = repo
        .working_copy_id()
        .expect("the working copy is read")
        .expect("jj has a working-copy commit");
    match repo.annotate(Utf8Path::new("a.txt"), &working_copy) {
        Err(VcsError::Conflicted { path, rev }) => {
            assert_eq!(path, "a.txt");
            assert_eq!(rev, working_copy.as_str());
        }
        other => panic!("expected Conflicted, got {other:?}"),
    }
}

#[test]
fn a_commit_id_reads_its_own_tree_not_a_merge_of_parents() {
    let (fixture, [left, _]) = conflicted_merge_of_sides();
    let rev = vcs::RevSpec::Commit(vcs::CommitId::new(left));
    assert_eq!(
        fixture
            .open()
            .file_at(Utf8Path::new("a.txt"), &rev)
            .expect("the commit is read")
            .as_deref(),
        Some(&b"left\n"[..])
    );
}

#[test]
fn the_parents_of_a_merge_are_two_commits() {
    let (fixture, mut sides) = conflicted_merge_of_sides();
    let mut parents: Vec<_> = fixture
        .open()
        .commits("@-")
        .expect("the parents resolve")
        .into_iter()
        .map(vcs::CommitId::into_string)
        .collect();
    parents.sort();
    sides.sort();
    assert_eq!(parents, sides);
}

#[test]
fn a_conflict_of_three_sides_is_listed_once() {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("a.txt", b"a\n")]);
    let sides: [&[u8]; 3] = [b"one\n", b"two\n", b"three\n"];
    let sides = sides.map(|bytes| fixture.commit_on(&[&base], "side", &[("a.txt", bytes)]));
    fixture.check_out(&sides.each_ref());
    let conflicts = fixture.open().conflicts().expect("the conflicts are read");
    assert_eq!(conflicts, [Utf8PathBuf::from("a.txt")]);
}

#[test]
fn a_conflict_of_three_sides_reads_three_sides_and_two_bases_in_order() {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("a.txt", b"a\n")]);
    let sides: [&[u8]; 3] = [b"one\n", b"two\n", b"three\n"];
    let commits = sides.map(|bytes| fixture.commit_on(&[&base], "side", &[("a.txt", bytes)]));
    fixture.check_out(&commits.each_ref());
    let conflict = fixture
        .open()
        .read_conflict(Utf8Path::new("a.txt"))
        .expect("the conflict is read")
        .expect("a.txt is conflicted");
    let contents = |terms: &[vcs::ConflictTerm]| {
        terms.iter().map(|term| term.content.clone()).collect::<Vec<_>>()
    };
    let file = |bytes: &[u8]| TermContent::File { bytes: bytes.to_vec(), executable: false };
    assert_eq!(contents(&conflict.sides), sides.map(file));
    assert_eq!(contents(&conflict.bases), [file(b"a\n"), file(b"a\n")]);
}

#[test]
fn sides_that_differ_only_in_the_executable_bit_merge_cleanly() {
    // Two sides set the bit and one leaves it: jj counts the two equal changes as one, so the
    // bit resolves to set and the path holds no conflict.
    const BYTES: &[u8] = b"same\n";
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("a.sh", BYTES)]);
    let sides = [Entry::Executable(BYTES), Entry::Executable(BYTES), Entry::File(BYTES)]
        .map(|entry| fixture.commit_entries_on(&[&base], "side", &[("a.sh", entry)]));
    fixture.check_out(&sides.each_ref());
    let repo = fixture.open();
    assert_eq!(repo.conflicts().expect("the conflicts are read"), Vec::<Utf8PathBuf>::new());
    assert_eq!(repo.read_conflict(Utf8Path::new("a.sh")).expect("the conflict is read"), None);
}

#[test]
fn a_directory_against_files_is_a_conflict_with_a_directory_term() {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("d", b"a\n")]);
    let left = fixture.commit_on(&[&base], "left", &[("d/inner.txt", b"inner\n")]);
    let right = fixture.commit_on(&[&base], "right", &[("d", b"right\n")]);
    fixture.check_out(&[&left, &right]);
    let repo = fixture.open();
    assert_eq!(repo.conflicts().expect("the conflicts are read"), [Utf8PathBuf::from("d")]);
    let conflict = repo
        .read_conflict(Utf8Path::new("d"))
        .expect("the conflict is read")
        .expect("d is conflicted");
    let file = |bytes: &[u8]| TermContent::File { bytes: bytes.to_vec(), executable: false };
    let contents = |terms: Vec<vcs::ConflictTerm>| {
        terms.into_iter().map(|term| term.content).collect::<Vec<_>>()
    };
    assert_eq!(contents(conflict.bases), [file(b"a\n")]);
    assert_eq!(
        contents(conflict.sides),
        [TermContent::Other(vcs::EntryKind::Directory), file(b"right\n")]
    );
}

/// jj's label for a fixture commit in conflict markers: change ID and commit ID to eight
/// characters, then the description's first line in quotes.
fn jj_label(committed: &vcs_jj::testing::Committed, summary: &str) -> vcs::Term {
    vcs::Term {
        label: Some(format!(
            "{} {} \"{summary}\"",
            &committed.change_id[..8],
            &committed.commit[..8]
        )),
        change: None,
    }
}

#[test]
fn each_term_of_a_conflict_takes_jjs_label_for_its_commit() {
    let fixture = Fixture::new();
    let [base, left, right] = fixture.three_way("a.txt", [b"a\n", b"left\n", b"right\n"]);
    let conflict = fixture
        .open()
        .read_conflict(Utf8Path::new("a.txt"))
        .expect("the conflict is read")
        .expect("a.txt is conflicted");
    let terms = |terms: &[vcs::ConflictTerm]| {
        terms.iter().map(|term| term.term.clone()).collect::<Vec<_>>()
    };
    assert_eq!(terms(&conflict.sides), [jj_label(&left, "left"), jj_label(&right, "right")]);
    assert_eq!(terms(&conflict.bases), [jj_label(&base, "base")]);
}

/// A working copy that merges two parents whose `a.txt` conflict, checked out to disk.
fn checked_out_conflict(left: &[u8], right: &[u8]) -> Fixture {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("a.txt", b"a\n"), ("clean.txt", b"c\n")]);
    let left = fixture.commit_on(&[&base], "left", &[("a.txt", left), ("clean.txt", b"c\n")]);
    let right = fixture.commit_on(&[&base], "right", &[("a.txt", right), ("clean.txt", b"c\n")]);
    fixture.check_out(&[&left, &right]);
    fixture.check_out_to_disk();
    fixture
}

fn recorded(fixture: &Fixture, path: &str) -> Option<vcs::Recorded> {
    fixture.open().recorded(Utf8Path::new(path)).expect("the working copy's state reads")
}

#[test]
fn a_file_as_jj_wrote_it_is_recorded_with_its_marker_length() {
    let fixture = checked_out_conflict(b"left\n", b"right\n");
    assert_eq!(recorded(&fixture, "a.txt"), Some(vcs::Recorded { marker_length: Some(7) }));
    assert_eq!(recorded(&fixture, "clean.txt"), Some(vcs::Recorded { marker_length: None }));
}

#[test]
fn marker_like_lines_lengthen_jjs_markers_by_four() {
    // The longest marker-like line is a run of 7, so jj writes markers of 7 + 4.
    let fixture = checked_out_conflict(b"<<<<<<< left\n", b"right\n");
    assert_eq!(recorded(&fixture, "a.txt").and_then(|r| r.marker_length), Some(11));
}

#[test]
fn an_unknown_file_is_unrecorded() {
    let fixture = checked_out_conflict(b"left\n", b"right\n");
    fixture.write("new.txt", b"new\n");
    assert_eq!(recorded(&fixture, "new.txt"), None);
}

#[test]
fn a_file_checked_out_from_another_conflict_is_stale() {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let left = fixture.commit_on(&[&base], "left", &[("a.txt", b"left\n"), ("b.txt", b"b\n")]);
    let right = fixture.commit_on(&[&base], "right", &[("a.txt", b"right\n"), ("b.txt", b"b\n")]);
    let other = fixture.commit_on(&[&base], "other", &[("a.txt", b"other\n"), ("b.txt", b"b\n")]);
    fixture.check_out(&[&left, &right]);
    fixture.check_out_to_disk();
    // `@` moves, as in another workspace, and the files on disk stay as they were.
    fixture.check_out(&[&left, &other]);
    let error = fixture
        .open()
        .recorded(Utf8Path::new("a.txt"))
        .expect_err("a.txt on disk is the old conflict");
    assert!(matches!(&error, VcsError::StaleWorkingCopy(path) if path == "a.txt"), "{error:?}");
    assert_eq!(
        recorded(&fixture, "b.txt"),
        Some(vcs::Recorded { marker_length: None }),
        "b.txt is the same in both"
    );
}

#[test]
fn a_new_working_copy_commit_with_the_same_conflict_is_not_stale() {
    let fixture = Fixture::new();
    let [_, left, right] = fixture.three_way("a.txt", [b"a\n", b"left\n", b"right\n"]);
    fixture.check_out_to_disk();
    fixture.check_out(&[&left, &right]);
    assert_eq!(recorded(&fixture, "a.txt"), Some(vcs::Recorded { marker_length: Some(7) }));
}

#[test]
fn a_third_parent_that_leaves_the_file_alone_is_not_stale() {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let left = fixture.commit_on(&[&base], "left", &[("a.txt", b"left\n"), ("b.txt", b"b\n")]);
    let right = fixture.commit_on(&[&base], "right", &[("a.txt", b"right\n"), ("b.txt", b"b\n")]);
    let third = fixture.commit_on(&[&base], "third", &[("a.txt", b"a\n"), ("b.txt", b"third\n")]);
    fixture.check_out(&[&left, &right]);
    fixture.check_out_to_disk();
    // `@`'s tree has three sides, and a.txt's conflict, simplified, is the one on disk.
    fixture.check_out(&[&left, &right, &third]);
    assert_eq!(recorded(&fixture, "a.txt"), Some(vcs::Recorded { marker_length: Some(7) }));
}

// The commits each input of a merge or a diff tool's copy may hold (spec §7.3).

fn id(committed: &vcs_jj::testing::Committed) -> vcs::CommitId {
    vcs::CommitId::new(committed.commit.clone())
}

#[test]
fn a_merges_inputs_may_hold_the_working_copy_its_parents_in_order_and_their_merge_base() {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("a.txt", b"a\n")]);
    let left = fixture.commit_on(&[&base], "left", &[("a.txt", b"left\n")]);
    let right = fixture.commit_on(&[&base], "right", &[("a.txt", b"right\n")]);
    let merge = fixture.commit_on(&[&left, &right], "merge", &[("a.txt", b"merged\n")]);
    fixture.edit(&merge);
    let every = vec![id(&merge), id(&left), id(&right), id(&base)];
    assert_eq!(
        fixture.open().merge_candidates().expect("the candidates are found"),
        vcs::MergeCandidates { shared: every, ..vcs::MergeCandidates::default() }
    );
}

#[test]
fn every_term_of_a_wider_merge_may_hold_the_working_copy_a_parent_or_their_merge_base() {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("a.txt", b"a\n")]);
    let one = fixture.commit_on(&[&base], "one", &[("a.txt", b"one\n")]);
    let two = fixture.commit_on(&[&base], "two", &[("a.txt", b"two\n")]);
    let three = fixture.commit_on(&[&base], "three", &[("a.txt", b"three\n")]);
    let merge = fixture.commit_on(&[&one, &two, &three], "merge", &[("a.txt", b"merged\n")]);
    fixture.edit(&merge);
    let candidates = fixture.open().merge_candidates().expect("the candidates are found");
    let every = vec![id(&merge), id(&one), id(&two), id(&three), id(&base)];
    assert_eq!(candidates.shared, every);
    assert_eq!(candidates.side(2).cloned().collect::<Vec<_>>(), every);
    assert_eq!(candidates.base(1).cloned().collect::<Vec<_>>(), every);
}

#[test]
fn parents_on_different_bases_offer_the_base_of_each_parent() {
    let fixture = Fixture::new();
    let first = fixture.commit_on(&[], "first", &[("a.txt", b"first\n")]);
    let x = fixture.commit_on(&[&first], "x", &[("a.txt", b"x\n")]);
    let second = fixture.commit_on(&[&first], "second", &[("a.txt", b"second\n")]);
    let y = fixture.commit_on(&[&second], "y", &[("a.txt", b"y\n")]);
    let z = fixture.commit_on(&[&second], "z", &[("a.txt", b"z\n")]);
    let bases = |parents: [&vcs_jj::testing::Committed; 3]| {
        let merge = fixture.commit_on(&parents, "merge", &[("a.txt", b"merged\n")]);
        fixture.edit(&merge);
        let candidates = fixture.open().merge_candidates().expect("the candidates are found");
        // After `@` and its three parents.
        candidates.shared[4..].to_vec()
    };
    assert_eq!(bases([&y, &z, &x]), [id(&second), id(&first)]);
    // `z` meets `y` at its base, not at the base of `x` and `y`.
    assert_eq!(bases([&x, &y, &z]), [id(&first), id(&second)]);
}

#[test]
fn parents_without_one_common_merge_base_offer_none() {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("a.txt", b"a\n")]);
    let left = fixture.commit_on(&[&base], "left", &[("a.txt", b"left\n")]);
    let right = fixture.commit_on(&[&base], "right", &[("a.txt", b"right\n")]);
    // Two merges of the same parents: criss-cross, so their two forks have two merge bases.
    let one = fixture.commit_on(&[&left, &right], "one", &[("a.txt", b"one\n")]);
    let two = fixture.commit_on(&[&left, &right], "two", &[("a.txt", b"two\n")]);
    let third = fixture.commit_on(&[&base], "third", &[("a.txt", b"third\n")]);
    let merge = fixture.commit_on(&[&one, &two, &third], "merge", &[("a.txt", b"merged\n")]);
    fixture.edit(&merge);
    let candidates = fixture.open().merge_candidates().expect("the candidates are found");
    assert_eq!(candidates.shared, vec![id(&merge), id(&one), id(&two), id(&third)]);
}

#[test]
fn with_one_parent_a_merges_inputs_may_hold_the_working_copy_or_its_parent() {
    let fixture = Fixture::new();
    let one = fixture.commit_on(&[], "one", &[("a.txt", b"a\n")]);
    let two = fixture.commit_on(&[&one], "two", &[("a.txt", b"b\n")]);
    fixture.edit(&two);
    let every = vec![id(&two), id(&one)];
    assert_eq!(
        fixture.open().merge_candidates().expect("the candidates are found"),
        vcs::MergeCandidates { shared: every, ..vcs::MergeCandidates::default() }
    );
}

#[test]
fn parents_on_the_root_commit_offer_it_as_their_merge_base() {
    let fixture = Fixture::new();
    let left = fixture.commit_on(&[], "left", &[("a.txt", b"left\n")]);
    let right = fixture.commit_on(&[], "right", &[("a.txt", b"right\n")]);
    let merge = fixture.commit_on(&[&left, &right], "merge", &[("a.txt", b"merged\n")]);
    fixture.edit(&merge);
    // Both parents sit on the root commit, so their one merge base is the root.
    let root = vcs::CommitId::new(format!("{ROOT_COMMIT}{}", "0".repeat(32)));
    let every = vec![id(&merge), id(&left), id(&right), root];
    assert_eq!(
        fixture.open().merge_candidates().expect("the candidates are found"),
        vcs::MergeCandidates { shared: every, ..vcs::MergeCandidates::default() }
    );
}

#[test]
fn a_diff_tools_copy_may_hold_the_parent_then_the_working_copy() {
    let fixture = Fixture::new();
    let one = fixture.commit_on(&[], "one", &[("a.txt", b"a\n")]);
    let two = fixture.commit_on(&[&one], "two", &[("a.txt", b"b\n")]);
    fixture.edit(&two);
    assert_eq!(fixture.open().copy_candidates().expect("@ reads"), vec![id(&one), id(&two)]);
}

#[test]
fn a_diff_tools_copy_of_a_merge_may_hold_only_the_working_copy() {
    let fixture = Fixture::new();
    let left = fixture.commit_on(&[], "left", &[("a.txt", b"left\n")]);
    let right = fixture.commit_on(&[], "right", &[("a.txt", b"right\n")]);
    let merge = fixture.commit_on(&[&left, &right], "merge", &[("a.txt", b"merged\n")]);
    fixture.edit(&merge);
    assert_eq!(fixture.open().copy_candidates().expect("@ reads"), vec![id(&merge)]);
}

#[test]
fn the_working_copy_is_a_commit() {
    let fixture = Fixture::new();
    let one = fixture.commit_on(&[], "one", &[("a.txt", b"a\n")]);
    fixture.edit(&one);
    assert_eq!(fixture.open().working_copy_id().expect("@ reads"), Some(id(&one)));
}

#[test]
fn jj_has_no_index_to_stage_on_and_no_conflict_style() {
    let repo = Fixture::new().open();
    assert_eq!(repo.index_base().expect("nothing to read"), None);
    assert_eq!(repo.conflict_style().expect("jj reads no style"), None);
}
