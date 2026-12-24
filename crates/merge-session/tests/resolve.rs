//! `resolve`'s inputs from conflicts in git, colocated jj and internal jj repositories built
//! through gix and jj-lib (`DESIGN.md` §D5.3).

use std::path::Path;

use camino::{Utf8Path, Utf8PathBuf};
use merge_content::ByteLimit;
use merge_core::document::{Labels, MergeDocument, MergeOptions, Output};
use merge_core::merge3::Inputs;
use merge_core::text::{DecodeError, Text};
use merge_session::repository::{Discovery, RunRepository};
use merge_session::resolve::{self, Conflicted, Destination, Loaded, ResolveError, Snapshot};
use merge_session::{EncodedOutput, ExitCode, Recorded};
use vcs::testing::Entry;
use vcs::{EntryKind, RepoKind, VcsError};
use vcs_jj::NumberedLabel;
use vcs_jj::config::ConfigEnv;

/// git shortens commit IDs to this many characters in a small repository.
const GIT_SHORT: usize = 7;
/// jj's conflict labels show change and commit IDs to this many characters.
const JJ_SHORT: usize = 8;

const BASE: &[u8] = b"a\n";
const LEFT: &[u8] = b"left\n";
const RIGHT: &[u8] = b"right\n";

fn canonical(path: &Utf8Path) -> Utf8PathBuf {
    Utf8PathBuf::from_path_buf(dunce::canonicalize(path).expect("the path exists")).expect("UTF-8")
}

fn content(texts: &[merge_core::text::Text]) -> Vec<&str> {
    texts.iter().map(merge_core::text::Text::content).collect()
}

fn texts(loaded: &Loaded) -> (Vec<&str>, Vec<&str>) {
    (content(loaded.inputs.sides()), content(loaded.inputs.bases()))
}

fn labels(sides: &[&str], bases: &[&str]) -> Labels {
    let owned = |l: &[&str]| l.iter().map(|&s| s.to_owned()).collect();
    Labels::new(owned(sides), owned(bases))
}

/// `one`, then `left` on it as `HEAD` on `main`, `right` on `one` beside it, and the index
/// stopped on `conflicts` with `clean` at stage 0. Returns the short IDs of `one` and `right`.
fn git_stopped(
    clean: &[(&str, &[u8])],
    conflicts: &[(&str, [Option<Entry>; 3])],
) -> (vcs_git::testing::Fixture, [String; 2]) {
    let fixture = vcs_git::testing::Fixture::new();
    let one = fixture.commit("one", &[("a.txt", BASE)]);
    fixture.commit("left", &[("a.txt", LEFT)]);
    let right = fixture.commit_on(&[one], "right", &[("a.txt", RIGHT)]);
    fixture.stage_conflicts(clean, conflicts);
    fixture.write_pseudo_ref("MERGE_HEAD", right);
    let short = |id: gix::ObjectId| id.to_string()[..GIT_SHORT].to_owned();
    (fixture, [short(one), short(right)])
}

fn files(terms: [Option<&'static [u8]>; 3]) -> [Option<Entry<'static>>; 3] {
    terms.map(|t| t.map(Entry::File))
}

const BOTH_CHANGED: [Option<&[u8]>; 3] = [Some(BASE), Some(LEFT), Some(RIGHT)];

/// [`resolve::load`] in the repository a `resolve` in `cwd` on `path` finds, with jj's
/// default config for its snapshots.
fn load(cwd: &Path, path: &Path) -> Result<Loaded, ResolveError> {
    let mut run = Discovery::new(ConfigEnv::default()).of_resolve(cwd, Some(path));
    resolve::load(&mut run, cwd, path, Snapshot::Take)
}

/// [`resolve::conflicted`] in the repository holding `cwd`, with jj's default config.
fn conflicted(cwd: &Path) -> Result<Conflicted, ResolveError> {
    resolve::conflicted(&mut Discovery::new(ConfigEnv::default()).find([cwd]))
}

#[test]
fn a_git_conflict_has_no_earlier_resolutions_to_look_for() {
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    let loaded =
        load(fixture.root().as_std_path(), Path::new("a.txt")).expect("the conflict loads");
    assert!(loaded.destination.earlier_source(loaded.repo).is_none());
}

#[test]
fn a_git_conflict_loads_its_stages_titled_by_the_stopped_merge() {
    let (fixture, [one, right]) =
        git_stopped(&[("clean.txt", b"c\n")], &[("a.txt", files(BOTH_CHANGED))]);
    let loaded =
        load(fixture.root().as_std_path(), Path::new("a.txt")).expect("the conflict loads");
    assert_eq!(texts(&loaded), (vec!["left\n", "right\n"], vec!["a\n"]));
    assert_eq!(
        loaded.labels,
        labels(&["main", &format!("{right} right")], &[&format!("{one} one")])
    );
    assert_eq!(loaded.repo, Some(RepoKind::Git));
    assert_eq!(loaded.path, Utf8PathBuf::from("a.txt"));
    assert_eq!(
        loaded.destination.file(),
        Some(canonical(fixture.root()).join("a.txt").as_std_path())
    );
}

#[test]
fn an_absent_term_is_an_empty_text() {
    let (fixture, _) = git_stopped(
        &[],
        &[
            ("new.txt", files([None, Some(LEFT), Some(RIGHT)])),
            ("gone.txt", files([Some(BASE), Some(LEFT), None])),
        ],
    );
    let root = fixture.root().as_std_path();
    let added = load(root, Path::new("new.txt")).expect("add/add loads");
    assert_eq!(texts(&added), (vec!["left\n", "right\n"], vec![""]));
    let deleted = load(root, Path::new("gone.txt")).expect("modify/delete loads");
    assert_eq!(texts(&deleted), (vec!["left\n", ""], vec!["a\n"]));
}

#[test]
fn a_path_resolves_against_the_working_directory() {
    let (fixture, _) = git_stopped(&[], &[("src/b.txt", files(BOTH_CHANGED))]);
    let src = fixture.root().join("src");
    std::fs::create_dir_all(&src).expect("the directory is made");
    let loaded = load(src.as_std_path(), Path::new("b.txt")).expect("the conflict loads");
    assert_eq!(loaded.path, Utf8PathBuf::from("src/b.txt"));
    assert_eq!(
        loaded.destination.file(),
        Some(canonical(fixture.root()).join("src/b.txt").as_std_path())
    );
    assert_eq!(texts(&loaded), (vec!["left\n", "right\n"], vec!["a\n"]));
}

fn jj_label(committed: &vcs_jj::testing::Committed, summary: &str) -> String {
    format!("{} {} \"{summary}\"", &committed.change_id[..JJ_SHORT], &committed.commit[..JJ_SHORT])
}

fn jj_conflict(fixture: &vcs_jj::testing::Fixture) -> [String; 3] {
    let [base, left, right] = fixture.three_way("a.txt", [BASE, LEFT, RIGHT]);
    fixture.check_out_to_disk();
    [jj_label(&base, "base"), jj_label(&left, "left"), jj_label(&right, "right")]
}

#[test]
fn the_conflicted_paths_are_listed_in_order() {
    let (fixture, _) = git_stopped(
        &[("clean.txt", b"c\n")],
        &[("z.txt", files(BOTH_CHANGED)), ("src/b.txt", files(BOTH_CHANGED))],
    );
    let listed = conflicted(fixture.root().as_std_path()).expect("the list is read");
    assert_eq!(listed.root, canonical(fixture.root()));
    assert_eq!(listed.paths, [Utf8PathBuf::from("src/b.txt"), Utf8PathBuf::from("z.txt")]);
}

#[test]
fn outside_a_repository_a_file_without_markers_is_not_conflicted() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(dir.path().join("a.txt"), "a\n").expect("written");
    let error = load(dir.path(), Path::new("a.txt")).expect_err("no conflict");
    assert!(matches!(&error, ResolveError::NotConflicted(path) if path == "a.txt"), "{error:?}");
    let error = conflicted(dir.path()).expect_err("no repository");
    assert!(matches!(error, ResolveError::Vcs(VcsError::NotARepository(_))), "{error:?}");
}

const DIFF3: &[u8] = b"a\n<<<<<<< ours\nL\n||||||| anc\nB\n=======\nR\n>>>>>>> theirs\nz\n";

#[test]
fn a_clean_file_with_markers_opens_from_them() {
    let (fixture, _) = git_stopped(&[("m.txt", b"m\n")], &[("a.txt", files(BOTH_CHANGED))]);
    fixture.write("src/m.txt", DIFF3);
    let loaded =
        load(fixture.root().as_std_path(), Path::new("src/m.txt")).expect("the markers load");
    assert_eq!(texts(&loaded), (vec!["a\nL\nz\n", "a\nR\nz\n"], vec!["a\nB\nz\n"]));
    assert_eq!(loaded.labels, labels(&["ours", "theirs"], &["anc"]));
    assert_eq!(loaded.repo, Some(RepoKind::Git));
    assert_eq!(loaded.path, Utf8PathBuf::from("src/m.txt"));
    assert_eq!(
        loaded.destination.file(),
        Some(canonical(fixture.root()).join("src/m.txt").as_std_path())
    );
}

#[test]
fn outside_a_repository_a_file_with_markers_opens_from_them() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(dir.path().join("m.txt"), DIFF3).expect("written");
    let loaded = load(dir.path(), Path::new("m.txt")).expect("the markers load");
    assert_eq!(texts(&loaded), (vec!["a\nL\nz\n", "a\nR\nz\n"], vec!["a\nB\nz\n"]));
    assert_eq!(loaded.repo, None);
    assert_eq!(loaded.path, Utf8PathBuf::from("m.txt"));
    let dir = Utf8Path::from_path(dir.path()).expect("UTF-8");
    assert_eq!(loaded.destination.file(), Some(canonical(dir).join("m.txt").as_std_path()));
}

/// git's two-way markers for `a.txt`'s conflict: they hold no base.
const MERGE_STYLE: &[u8] = b"<<<<<<< ours\nleft\n=======\nright\n>>>>>>> theirs\n";

#[test]
fn from_outside_any_repository_a_path_into_one_loads_from_it() {
    let outer = tempfile::tempdir().expect("a temporary directory");
    let outer_root = Utf8Path::from_path(outer.path()).expect("UTF-8");
    let fixture = vcs_git::testing::Fixture::new_in(outer_root);
    let one = fixture.commit("one", &[("a.txt", BASE)]);
    fixture.commit("left", &[("a.txt", LEFT)]);
    let right = fixture.commit_on(&[one], "right", &[("a.txt", RIGHT)]);
    fixture.stage_conflicts(&[], &[("a.txt", files(BOTH_CHANGED))]);
    fixture.write_pseudo_ref("MERGE_HEAD", right);
    fixture.write("a.txt", MERGE_STYLE);
    let into =
        fixture.root().strip_prefix(outer_root).expect("the repository is inside").join("a.txt");
    let loaded = load(outer.path(), into.as_std_path()).expect("the conflict loads");
    assert_eq!(texts(&loaded), (vec!["left\n", "right\n"], vec!["a\n"]));
    assert_eq!(loaded.repo, Some(RepoKind::Git));
    assert_eq!(loaded.path, Utf8PathBuf::from("a.txt"));
    assert_eq!(
        loaded.destination.file(),
        Some(canonical(fixture.root()).join("a.txt").as_std_path())
    );
}

#[test]
fn malformed_markers_name_the_file_and_line() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(dir.path().join("m.txt"), "<<<<<<< x\nL\n=======\n").expect("written");
    let error = load(dir.path(), Path::new("m.txt")).expect_err("unclosed");
    assert!(
        matches!(&error, ResolveError::Markers { path, source: merge_core::markers::MarkerError::Unclosed { line: 1 } } if path == "m.txt"),
        "{error:?}"
    );
    assert_eq!(error.to_string(), "m.txt: line 1: the conflict is not closed");
}

#[test]
fn a_missing_clean_file_cannot_be_read() {
    let fixture = vcs_git::testing::Fixture::new();
    fixture.commit("one", &[("a.txt", BASE)]);
    let error = load(fixture.root().as_std_path(), Path::new("gone.txt")).expect_err("missing");
    assert!(
        matches!(&error, ResolveError::Read { path, source } if path == "gone.txt" && source.kind() == std::io::ErrorKind::NotFound),
        "{error:?}"
    );
}

#[test]
fn a_path_outside_the_repository_is_refused() {
    let outer = tempfile::tempdir().expect("a temporary directory");
    let outer_root = Utf8Path::from_path(outer.path()).expect("UTF-8");
    let fixture = vcs_git::testing::Fixture::new_in(outer_root);
    fixture.commit("one", &[("a.txt", BASE)]);
    std::fs::write(outer.path().join("x.txt"), "x\n").expect("written");
    let error = load(fixture.root().as_std_path(), Path::new("../x.txt"))
        .expect_err("outside the repository");
    let expected = canonical(outer_root).join("x.txt");
    assert!(
        matches!(&error, ResolveError::Vcs(VcsError::OutsideRepository(path)) if *path == expected),
        "{error:?}"
    );
}

#[test]
fn a_clean_path_is_not_conflicted() {
    let (fixture, _) = git_stopped(&[("clean.txt", b"c\n")], &[("a.txt", files(BOTH_CHANGED))]);
    fixture.write("clean.txt", b"c\n");
    let error = load(fixture.root().as_std_path(), Path::new("clean.txt")).expect_err("clean");
    assert!(
        matches!(&error, ResolveError::NotConflicted(path) if path == "clean.txt"),
        "{error:?}"
    );
    assert_eq!(error.to_string(), "clean.txt is not conflicted");
}

#[test]
fn a_binary_term_is_refused_by_name() {
    let (fixture, [_, right]) =
        git_stopped(&[], &[("a.bin", files([Some(BASE), Some(LEFT), Some(b"\0\x01binary")]))]);
    let error = load(fixture.root().as_std_path(), Path::new("a.bin")).expect_err("binary");
    match &error {
        ResolveError::NotText { path, term, .. } => {
            assert_eq!(path, "a.bin");
            assert_eq!(term, &format!("side 2 ({right} right)"));
        }
        other => panic!("expected NotText, got {other:?}"),
    }
    assert!(
        error.to_string().starts_with(&format!("a.bin: side 2 ({right} right) is not text: ")),
        "{error}"
    );
}

#[test]
fn a_symlink_term_is_refused_by_name_and_kind() {
    let (fixture, _) = git_stopped(
        &[],
        &[(
            "link",
            [Some(Entry::File(BASE)), Some(Entry::Symlink("target")), Some(Entry::File(RIGHT))],
        )],
    );
    let error = load(fixture.root().as_std_path(), Path::new("link")).expect_err("a symlink");
    assert!(
        matches!(&error, ResolveError::NotAFile { path, term, kind: EntryKind::Symlink }
            if path == "link" && term == "side 1 (main)"),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "link: side 1 (main) is a symlink; only text conflicts can be resolved"
    );
}

#[test]
fn a_conflict_deleted_on_every_side_is_refused() {
    // git's ort strategy leaves the base alone at a name both sides renamed away from.
    let (fixture, _) = git_stopped(&[], &[("a.txt", files([Some(BASE), None, None]))]);
    let error = load(fixture.root().as_std_path(), Path::new("a.txt")).expect_err("no sides");
    assert!(
        matches!(&error, ResolveError::DeletedEverywhere(path) if path == "a.txt"),
        "{error:?}"
    );
    assert_eq!(error.to_string(), "a.txt is deleted on every side; nothing to merge");
    assert!(error.is_refusal());
}

#[test]
fn a_conflict_with_one_side_present_loads() {
    let (fixture, _) = git_stopped(&[], &[("a.txt", files([None, Some(LEFT), None]))]);
    let loaded =
        load(fixture.root().as_std_path(), Path::new("a.txt")).expect("the conflict loads");
    assert_eq!(texts(&loaded), (vec!["left\n", ""], vec![""]));
}

#[test]
fn only_errors_about_the_file_itself_are_refusals() {
    let path = || Utf8PathBuf::from("a.txt");
    assert!(ResolveError::ResolvedInWorkingTree(path()).is_refusal());
    assert!(
        ResolveError::NotAFile {
            path: path(),
            term: "base 1".to_owned(),
            kind: EntryKind::Symlink
        }
        .is_refusal()
    );
    assert!(!ResolveError::NotConflicted(path()).is_refusal());
    assert!(!ResolveError::Vcs(VcsError::NotARepository(path())).is_refusal());
}

#[test]
fn a_term_without_a_title_is_named_by_position() {
    let fixture = vcs_git::testing::Fixture::new();
    fixture.commit("one", &[("a.txt", BASE)]);
    fixture.stage_conflicts(
        &[],
        &[("d", [Some(Entry::Submodule), Some(Entry::File(LEFT)), Some(Entry::File(RIGHT))])],
    );
    let error = load(fixture.root().as_std_path(), Path::new("d")).expect_err("a submodule");
    assert_eq!(error.to_string(), "d: base 1 is a submodule; only text conflicts can be resolved");
}

/// A jj conflict in `a.txt` between `left` and `right` over `a\n`, checked out to disk.
fn jj_on_disk(left: &[u8], right: &[u8]) -> vcs_jj::testing::Fixture {
    let fixture = vcs_jj::testing::Fixture::new();
    fixture.three_way("a.txt", [BASE, left, right]);
    fixture.check_out_to_disk();
    fixture
}

/// The file git writes for `BOTH_CHANGED`, in its diff3 style.
const GIT_MARKERS: &[u8] = b"<<<<<<< ours\nleft\n||||||| base\na\n=======\nright\n>>>>>>> theirs\n";

#[test]
fn a_git_file_as_git_wrote_it_loads_from_the_stages() {
    // The labels and the marker style differ from triad's; the conflict is the same.
    let (fixture, [one, right]) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    fixture.write("a.txt", GIT_MARKERS);
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    assert_eq!(loaded.marker_length, None);
    assert_eq!(texts(&loaded), (vec!["left\n", "right\n"], vec!["a\n"]));
    assert_eq!(
        loaded.labels,
        labels(&["main", &format!("{right} right")], &[&format!("{one} one")])
    );
}

#[test]
fn a_git_conflict_whose_markers_pass_the_limit_is_refused_before_they_are_compared() {
    use merge_content::{ByteLimit, LimitError};
    use merge_session::MarkerLimitError;
    // Markers 262_144 wide: four bare lines and their newlines take 1_048_580 bytes.
    let left = format!("{}\n", "<".repeat(262_143)).into_bytes();
    let terms = [Some(Entry::File(BASE)), Some(Entry::File(&left)), Some(Entry::File(RIGHT))];
    let (fixture, _) = git_stopped(&[], &[("a.txt", terms)]);
    fixture.write("a.txt", GIT_MARKERS);
    let limit = ByteLimit::from_mib(1).expect("1 MiB is a limit");
    let root = fixture.root().as_std_path();
    let mut run = Discovery::new(ConfigEnv::default()).with_limit(limit).of_resolve(root, None);
    let error = resolve::load(&mut run, root, Path::new("a.txt"), Snapshot::Take)
        .expect_err("the markers pass the limit");
    assert!(error.is_refusal(), "a run over every file skips it");
    match error {
        ResolveError::MarkerLimit { path, source } => {
            assert_eq!(path, "a.txt");
            assert_eq!(
                source,
                MarkerLimitError {
                    width: 262_144,
                    bytes: LimitError { actual: 1_048_580, limit: 1_048_576 }
                }
            );
        }
        other => panic!("expected a marker limit error, got {other:?}"),
    }
}

#[test]
fn git_leaves_the_marker_length_to_the_tool_though_a_side_holds_a_marker_like_line() {
    let marker_like: [Option<&[u8]>; 3] = [Some(BASE), Some(b"<<<<<<< left\n"), Some(RIGHT)];
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(marker_like))]);
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    assert_eq!(loaded.repo, Some(RepoKind::Git));
    assert_eq!(loaded.marker_length, None);
}

#[test]
fn a_git_file_edited_beside_its_markers_opens_from_them() {
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    fixture.write("a.txt", &[b"edited\n", GIT_MARKERS].concat());
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    assert_eq!(texts(&loaded), (vec!["edited\nleft\n", "edited\nright\n"], vec!["edited\na\n"]));
    // jj's default `base` counts as no label (`DESIGN.md` §D5.7).
    assert_eq!(loaded.labels, labels(&["ours", "theirs"], &[""]));
    assert_eq!(loaded.repo, Some(RepoKind::Git));
    assert_eq!(loaded.path, Utf8PathBuf::from("a.txt"));
    assert_eq!(
        loaded.destination.file(),
        Some(canonical(fixture.root()).join("a.txt").as_std_path())
    );
    assert_eq!(loaded.marker_length, None);
}

/// Two conflicts, at lines 2 and 4.
const TWO_CONFLICTS: [Option<&[u8]>; 3] =
    [Some(b"a\nb\nc\nd\ne\n"), Some(b"a\nL1\nc\nL2\ne\n"), Some(b"a\nR1\nc\nR2\ne\n")];

#[test]
fn a_git_file_with_one_conflict_resolved_by_hand_opens_from_its_markers() {
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(TWO_CONFLICTS))]);
    fixture.write(
        "a.txt",
        b"a\nL1\nc\n<<<<<<< ours\nL2\n||||||| base\nd\n=======\nR2\n>>>>>>> theirs\ne\n",
    );
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    assert_eq!(
        texts(&loaded),
        (vec!["a\nL1\nc\nL2\ne\n", "a\nL1\nc\nR2\ne\n"], vec!["a\nL1\nc\nd\ne\n"])
    );
}

#[test]
fn a_git_file_with_both_conflicts_as_git_wrote_them_loads_from_the_stages() {
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(TWO_CONFLICTS))]);
    fixture.write(
        "a.txt",
        b"a\n<<<<<<< HEAD\nL1\n=======\nR1\n>>>>>>> right\nc\n\
          <<<<<<< HEAD\nL2\n=======\nR2\n>>>>>>> right\ne\n",
    );
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    assert_eq!(
        texts(&loaded),
        (vec!["a\nL1\nc\nL2\ne\n", "a\nR1\nc\nR2\ne\n"], vec!["a\nb\nc\nd\ne\n"])
    );
}

#[test]
fn a_git_file_in_zdiff3_style_loads_from_the_stages() {
    // zdiff3 moves the lines both sides share out of the conflict.
    let shared: [Option<&[u8]>; 3] = [Some(b"a\n"), Some(b"s\nL\ne\n"), Some(b"s\nR\ne\n")];
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(shared))]);
    fixture.write("a.txt", b"s\n<<<<<<< HEAD\nL\n||||||| base\na\n=======\nR\n>>>>>>> right\ne\n");
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    assert_eq!(texts(&loaded), (vec!["s\nL\ne\n", "s\nR\ne\n"], vec!["a\n"]));
}

#[test]
fn a_git_file_with_broken_markers_is_refused_and_names_the_line() {
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    fixture.write("a.txt", b"<<<<<<< ours\nleft\n=======\nright\n");
    let error = load(fixture.root().as_std_path(), Path::new("a.txt"))
        .expect_err("the conflict is not closed");
    assert_eq!(error.to_string(), "a.txt: line 1: the conflict is not closed");
    assert!(error.is_refusal());
}

#[test]
fn a_git_conflict_resolved_by_hand_in_the_working_tree_is_refused() {
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    fixture.write("a.txt", b"resolved by hand\n");
    let error = load(fixture.root().as_std_path(), Path::new("a.txt")).expect_err("no markers");
    assert!(
        matches!(&error, ResolveError::ResolvedInWorkingTree(path) if path == "a.txt"),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "a.txt has no conflict markers left in the working tree; mark it resolved, or restore \
         the markers to merge it again"
    );
    assert!(error.is_refusal());
}

#[test]
fn a_git_conflict_with_markers_longer_than_seven_loads() {
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    fixture.write("a.txt", b"<<<<<<<<<< ours\nleft\n==========\nright\n>>>>>>>>>> theirs\n");
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    assert_eq!(texts(&loaded), (vec!["left\n", "right\n"], vec!["a\n"]));
}

#[test]
fn a_git_conflict_emptied_in_the_working_tree_is_refused() {
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    fixture.write("a.txt", b"");
    let error = load(fixture.root().as_std_path(), Path::new("a.txt")).expect_err("no markers");
    assert!(
        matches!(&error, ResolveError::ResolvedInWorkingTree(path) if path == "a.txt"),
        "{error:?}"
    );
}

#[test]
fn a_git_conflict_missing_from_the_working_tree_loads_from_its_stages() {
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    assert!(!fixture.root().join("a.txt").exists());
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    assert_eq!(texts(&loaded), (vec!["left\n", "right\n"], vec!["a\n"]));
}

#[test]
fn a_modify_delete_conflict_loads_although_git_writes_no_markers() {
    // git leaves the modified side in the working tree, without markers.
    let (fixture, _) = git_stopped(&[], &[("a.txt", files([Some(BASE), Some(LEFT), None]))]);
    fixture.write("a.txt", LEFT);
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    assert_eq!(texts(&loaded), (vec!["left\n", ""], vec!["a\n"]));
}

/// The bytes of `path` in `fixture`'s working tree.
fn on_disk(fixture: &vcs_git::testing::Fixture, path: &str) -> Vec<u8> {
    std::fs::read(fixture.root().join(path)).expect("the file is readable")
}

#[test]
fn a_binary_working_tree_file_is_refused_since_a_save_would_overwrite_it() {
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    fixture.write("a.txt", b"\0binary\n");
    let error = load(fixture.root().as_std_path(), Path::new("a.txt")).expect_err("binary");
    assert!(
        matches!(&error, ResolveError::WorkingTreeNotText { path, source: DecodeError::Binary }
            if path == "a.txt"),
        "{error:?}"
    );
    assert!(error.is_refusal(), "a run over every file skips it");
    assert_eq!(on_disk(&fixture, "a.txt"), b"\0binary\n");
}

#[test]
fn a_side_past_the_line_limit_is_refused_by_its_name() {
    let long: &[u8] = vec![b'\n'; ByteLimit::DEFAULT.max_lines() + 1].leak();
    let (fixture, _) = git_stopped(&[], &[("a.txt", files([Some(BASE), Some(LEFT), Some(long)]))]);
    fixture.write("a.txt", b"<<<<<<< ours\nleft\n=======\nright\n>>>>>>> theirs\n");
    let error = load(fixture.root().as_std_path(), Path::new("a.txt")).expect_err("too long");
    assert!(
        matches!(&error, ResolveError::NotText {
            path,
            term,
            source: DecodeError::TooManyLines { lines: 8_388_609, limit: 8_388_608 },
        } if path == "a.txt" && term.starts_with("side 2")),
        "{error:?}"
    );
    assert!(error.is_refusal(), "a run over every file skips it");
}

/// Each input is within the limit on lines, and the markers hold both sides, which together
/// are past it.
#[test]
fn an_unresolved_merge_triad_wrote_opens_again_when_its_sides_together_pass_the_line_limit() {
    let lines = ByteLimit::DEFAULT.max_lines() / 2 + 1;
    let [left, right] = ["l\n", "r\n"].map(|line| line.repeat(lines));
    let text = |content: &str| Text::from_utf8(content.to_owned());
    let inputs = Inputs::three_way(text("b\n"), text(&left), text(&right));
    let doc = MergeDocument::new(inputs, MergeOptions::default(), Labels::none())
        .expect("no labels fit any inputs");
    let Output::Conflicted(merged) = doc.output() else { panic!("the sides conflict") };
    let dir = tempfile::tempdir().expect("a directory");
    std::fs::write(dir.path().join("a.txt"), merged).expect("the merge is written");

    let loaded = load(dir.path(), Path::new("a.txt")).expect("it opens again");
    let sides: Vec<_> = loaded.inputs.sides().iter().map(Text::content).collect();
    assert!(sides == [left, right], "the sides come back whole");
}

#[test]
fn a_side_that_markers_rebuild_past_the_line_limit_is_refused_by_its_name() {
    let long = "\n".repeat(ByteLimit::DEFAULT.max_lines() + 1);
    let dir = tempfile::tempdir().expect("a directory");
    let markers = format!("<<<<<<< a\nleft\n=======\n{long}>>>>>>> b\n");
    std::fs::write(dir.path().join("a.txt"), markers).expect("the file is written");
    let error = load(dir.path(), Path::new("a.txt")).expect_err("too long");
    assert!(
        matches!(&error, ResolveError::NotText {
            path,
            term,
            source: DecodeError::TooManyLines { lines: 8_388_609, limit: 8_388_608 },
        } if path == "a.txt" && term == "side 2"),
        "{error:?}"
    );
}

#[test]
fn a_hand_edit_in_latin_1_is_text_and_refused_as_resolved() {
    // An editor saved the hand resolution in Latin-1: `caf\xe9` is `café`, Windows-1252 text
    // with no marker line.
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    fixture.write("a.txt", b"caf\xe9\n");
    let error = load(fixture.root().as_std_path(), Path::new("a.txt")).expect_err("Latin-1");
    assert!(
        matches!(&error, ResolveError::ResolvedInWorkingTree(path) if path == "a.txt"),
        "{error:?}"
    );
    assert_eq!(on_disk(&fixture, "a.txt"), b"caf\xe9\n");
}

#[test]
fn a_hand_edit_that_is_not_text_is_refused_at_its_first_bad_byte() {
    // A UTF-8 mark over Latin-1 bytes: the mark says UTF-8, and `\xe9` is not.
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    fixture.write("a.txt", b"\xEF\xBB\xBFcaf\xe9\n");
    let error = load(fixture.root().as_std_path(), Path::new("a.txt")).expect_err("not text");
    assert!(
        matches!(&error, ResolveError::WorkingTreeNotText {
            path,
            source: DecodeError::InvalidUtf8 { offset: 6 },
        } if path == "a.txt"),
        "{error:?}"
    );
    assert_eq!(on_disk(&fixture, "a.txt"), b"\xEF\xBB\xBFcaf\xe9\n");
}

#[cfg(unix)]
#[test]
fn an_unreadable_working_tree_file_fails_with_its_read_error() {
    use std::os::unix::fs::PermissionsExt as _;
    const NO_ACCESS: u32 = 0o000;
    const READ_WRITE: u32 = 0o644;
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    fixture.write("a.txt", b"<<<<<<< ours\nleft\n=======\nright\n>>>>>>> theirs\n");
    let file = fixture.root().join("a.txt");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(NO_ACCESS)).expect("chmod");
    let result = load(fixture.root().as_std_path(), Path::new("a.txt"));
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(READ_WRITE)).expect("chmod");
    let error = result.expect_err("unreadable");
    assert!(
        matches!(&error, ResolveError::Read { path, source }
            if path == "a.txt" && source.kind() == std::io::ErrorKind::PermissionDenied),
        "{error:?}"
    );
    assert!(!error.is_refusal(), "a run over every file stops");
}

/// Tests that build a jj repository. `script/pre-commit` leaves them out (`.config/nextest.toml`).
/// The stage numbers of `path`'s index entries in the fixture's repository.
fn git_stages(fixture: &vcs_git::testing::Fixture, path: &str) -> Vec<gix::index::entry::Stage> {
    let index = gix::open(fixture.root())
        .expect("the repository opens")
        .open_index()
        .expect("the index is read");
    index
        .entries()
        .iter()
        .filter(|entry| entry.path(&index) == path)
        .map(gix::index::Entry::stage)
        .collect()
}

#[test]
fn a_resolved_git_save_is_staged_as_git_add_stages_it() {
    use gix::index::entry::Stage;
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    let record = loaded.destination.record().cloned().expect("git holds the conflict");
    fixture.write("a.txt", b"merged\n");
    record.saved(ExitCode::Resolved).expect("the save is recorded");
    assert_eq!(git_stages(&fixture, "a.txt"), [Stage::Unconflicted]);
    assert_eq!(
        conflicted(fixture.root().as_std_path()).expect("listed").paths,
        Vec::<Utf8PathBuf>::new()
    );
}

#[test]
fn repeated_resolved_git_saves_stage_the_latest_bytes() {
    use vcs::{Repository, RevSpec};
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    let record = loaded.destination.record().cloned().expect("a conflict record");
    for bytes in [LEFT, RIGHT, b"final\n".as_slice()] {
        fixture.write("a.txt", bytes);
        record.clone().saved(ExitCode::Resolved).expect("recorded");
        assert_eq!(
            fixture.open().file_at(Utf8Path::new("a.txt"), &RevSpec::Index).unwrap(),
            Some(bytes.to_vec())
        );
    }
}

#[test]
fn git_markers_after_a_resolved_save_restore_the_original_conflict() {
    use vcs::Repository;
    let (fixture, _) = git_stopped(&[("clean.txt", b"kept\n")], &[("a.txt", files(BOTH_CHANGED))]);
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    let original = fixture.open().read_conflict(Utf8Path::new("a.txt")).unwrap();
    let record = loaded.destination.record().cloned().expect("a conflict record");
    fixture.write("a.txt", LEFT);
    record.saved(ExitCode::Resolved).expect("resolved");
    fixture.write("a.txt", GIT_MARKERS);
    record.saved(ExitCode::Conflicts).expect("conflicted");
    assert_eq!(fixture.open().read_conflict(Utf8Path::new("a.txt")).unwrap(), original);
    assert_eq!(
        fixture.open().file_at(Utf8Path::new("clean.txt"), &vcs::RevSpec::Index).unwrap(),
        Some(b"kept\n".to_vec())
    );
    fixture.write("a.txt", RIGHT);
    record.saved(ExitCode::Resolved).expect("resolved again");
    assert_eq!(
        fixture.open().file_at(Utf8Path::new("a.txt"), &vcs::RevSpec::Index).unwrap(),
        Some(RIGHT.to_vec())
    );
}

#[test]
fn a_git_save_with_markers_or_without_a_write_leaves_the_stages() {
    use gix::index::entry::Stage;
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    let record = loaded.destination.record().cloned().expect("git holds the conflict");
    fixture.write("a.txt", GIT_MARKERS);
    for code in [ExitCode::Conflicts, ExitCode::Cancelled, ExitCode::Error] {
        record.saved(code).expect("nothing to record");
        assert_eq!(
            git_stages(&fixture, "a.txt"),
            [Stage::Base, Stage::Ours, Stage::Theirs],
            "{code:?}"
        );
    }
}

/// The conflict at `a.txt` in `fixture`, opened and resolved to left.
fn resolved_to_left(fixture: &vcs_git::testing::Fixture) -> merge_session::resolve::Opened {
    use merge_core::document::{Command, MergeOptions, PickScope};
    use merge_core::merge3::Source;
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    let mut opened = loaded.open(MergeOptions::default()).expect("it aligns");
    opened
        .doc
        .apply(Command::PickAll { scope: PickScope::Unresolved, sources: vec![Source::Side(0)] })
        .expect("left is an input");
    opened
}

#[test]
fn a_resolved_save_writes_the_file_then_stages_it() {
    use gix::index::entry::Stage;
    use merge_core::document::OutputEnding;
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    let opened = resolved_to_left(&fixture);
    let code = EncodedOutput::new(&opened.doc, OutputEnding::Keep)
        .unwrap()
        .save(&opened.destination, None)
        .expect("the save is written and recorded");
    assert_eq!(code, merge_session::Written { code: ExitCode::Resolved, recorded: Recorded::Held });
    assert_eq!(std::fs::read(opened.destination.file().expect("a file")).expect("written"), LEFT);
    assert_eq!(git_stages(&fixture, "a.txt"), [Stage::Unconflicted]);
}

#[test]
fn a_save_after_git_add_elsewhere_is_written_and_says_the_index_is_left_alone() {
    use gix::index::entry::Stage;
    use merge_core::document::OutputEnding;
    use vcs::{Repository, RevSpec};
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    let opened = resolved_to_left(&fixture);
    // `git add a.txt` in another terminal, with the right side in the file.
    fixture.stage(&[("a.txt", RIGHT)]);
    let written = EncodedOutput::new(&opened.doc, OutputEnding::Keep)
        .unwrap()
        .save(&opened.destination, None)
        .expect("the save is written");
    assert_eq!(
        written,
        merge_session::Written { code: ExitCode::Resolved, recorded: Recorded::LeftAlone }
    );
    assert_eq!(std::fs::read(opened.destination.file().expect("a file")).expect("written"), LEFT);
    assert_eq!(git_stages(&fixture, "a.txt"), [Stage::Unconflicted]);
    assert_eq!(
        fixture.open().file_at(Utf8Path::new("a.txt"), &RevSpec::Index).unwrap(),
        Some(RIGHT.to_vec())
    );
    // Recording again finds the same index and says so again.
    let record = opened.destination.record().cloned().expect("git held the conflict");
    assert_eq!(record.resave(ExitCode::Resolved).expect("no error"), Recorded::LeftAlone);
}

#[test]
fn a_save_the_index_refuses_is_written_and_says_it_is_not_recorded() {
    use gix::index::entry::Stage;
    use merge_core::document::OutputEnding;
    use merge_session::SaveError;
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    let opened = resolved_to_left(&fixture);
    // Another git command holds the index.
    fixture.write(".git/index.lock", b"");
    let error = EncodedOutput::new(&opened.doc, OutputEnding::Keep)
        .unwrap()
        .save(&opened.destination, None)
        .expect_err("the index is locked");
    match &error {
        SaveError::Record { path, code: ExitCode::Resolved, source: VcsError::Backend { .. } } => {
            assert_eq!(path, "a.txt");
        }
        other => panic!("expected a record error, got {other:?}"),
    }
    assert!(
        error
            .to_string()
            .starts_with("a.txt is written, but the repository did not record the save: ")
    );
    assert_eq!(std::fs::read(opened.destination.file().expect("a file")).expect("written"), LEFT);
    assert_eq!(git_stages(&fixture, "a.txt"), [Stage::Base, Stage::Ours, Stage::Theirs]);
    // Once the lock goes, recording again stages the file written before.
    std::fs::remove_file(fixture.root().join(".git/index.lock")).expect("the lock is removed");
    let code = opened
        .destination
        .record()
        .cloned()
        .expect("git holds the conflict")
        .resave(ExitCode::Resolved);
    assert_eq!(code.expect("recorded"), Recorded::Held);
    assert_eq!(git_stages(&fixture, "a.txt"), [Stage::Unconflicted]);
}

#[test]
fn a_save_that_cannot_be_written_records_nothing() {
    use gix::index::entry::Stage;
    use merge_core::document::OutputEnding;
    use merge_session::SaveError;
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    let opened = resolved_to_left(&fixture);
    let output = fixture.root().join("missing").join("a.txt");
    let error = EncodedOutput::new(&opened.doc, OutputEnding::Keep)
        .unwrap()
        .save(
            &Destination::File {
                path: output.clone().into_std_path_buf(),
                record: opened.destination.record().cloned(),
            },
            None,
        )
        .expect_err("the directory is missing");
    assert!(
        matches!(&error, SaveError::Write(write) if write.path == output.as_std_path()),
        "{error:?}"
    );
    assert_eq!(git_stages(&fixture, "a.txt"), [Stage::Base, Stage::Ours, Stage::Theirs]);
}

#[test]
fn a_save_recorded_in_another_repository_is_refused_before_any_write() {
    use gix::index::entry::Stage;
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    let record = loaded.destination.record().cloned().expect("git holds the conflict");
    fixture.write("a.txt", b"merged\n");
    let (other, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    let mut run = RunRepository::find([other.root().as_std_path()]);
    let error = record.saved_in(&mut run, ExitCode::Resolved).expect_err("the run holds another");
    let expected = canonical(fixture.root()).join("a.txt");
    assert!(matches!(&error, VcsError::OutsideRepository(path) if *path == expected), "{error:?}");
    for repo in [&fixture, &other] {
        assert_eq!(git_stages(repo, "a.txt"), [Stage::Base, Stage::Ours, Stage::Theirs]);
    }
}

#[test]
fn a_save_through_the_runs_repository_stages_it_there_and_refuses_another() {
    use gix::index::entry::Stage;
    use merge_core::document::OutputEnding;
    use merge_session::SaveError;
    let (fixture, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    let opened = resolved_to_left(&fixture);
    let encoded = EncodedOutput::new(&opened.doc, OutputEnding::Keep).unwrap();
    let (other, _) = git_stopped(&[], &[("a.txt", files(BOTH_CHANGED))]);
    let mut elsewhere = RunRepository::find([other.root().as_std_path()]);
    let error = encoded
        .save(&opened.destination, Some(&mut elsewhere))
        .expect_err("the run holds another repository");
    assert!(
        matches!(&error, SaveError::Record { path, code: ExitCode::Resolved, source: VcsError::OutsideRepository(_) } if path == "a.txt"),
        "{error:?}"
    );
    assert_eq!(std::fs::read(opened.destination.file().expect("a file")).expect("written"), LEFT);
    assert_eq!(git_stages(&fixture, "a.txt"), [Stage::Base, Stage::Ours, Stage::Theirs]);
    let mut run = RunRepository::find([fixture.root().as_std_path()]);
    let code = encoded.save(&opened.destination, Some(&mut run)).expect("written and recorded");
    assert_eq!(code, merge_session::Written { code: ExitCode::Resolved, recorded: Recorded::Held });
    assert_eq!(git_stages(&fixture, "a.txt"), [Stage::Unconflicted]);
    assert_eq!(git_stages(&other, "a.txt"), [Stage::Base, Stage::Ours, Stage::Theirs]);
}

/// `opened` with every conflict taken from `side`, encoded as a save writes it.
fn taking(opened: &mut merge_session::resolve::Opened, side: usize) -> EncodedOutput {
    use merge_core::document::{Command, OutputEnding, PickScope};
    use merge_core::merge3::Source;
    opened
        .doc
        .apply(Command::PickAll { scope: PickScope::All, sources: vec![Source::Side(side)] })
        .expect("the side is an input");
    EncodedOutput::new(&opened.doc, OutputEnding::Keep).expect("it encodes")
}

const RESOLVED: merge_session::Written =
    merge_session::Written { code: ExitCode::Resolved, recorded: Recorded::Held };

#[test]
fn taking_the_deleted_side_removes_the_file_and_its_index_entries() {
    use gix::index::entry::Stage;
    // git leaves the side that is a file in the working tree.
    for (terms, on_disk, deleted) in
        [([Some(BASE), Some(LEFT), None], LEFT, 1), ([Some(BASE), None, Some(RIGHT)], RIGHT, 0)]
    {
        let (fixture, _) = git_stopped(&[("clean.txt", b"c\n")], &[("src/a.txt", files(terms))]);
        std::fs::create_dir_all(fixture.root().join("src")).expect("the directory is made");
        fixture.write("src/a.txt", on_disk);
        let loaded = load(fixture.root().as_std_path(), Path::new("src/a.txt")).expect("it loads");
        let mut opened = loaded.open(MergeOptions::default()).expect("it aligns");
        let saved = taking(&mut opened, deleted).save(&opened.destination, None);
        assert_eq!(saved.expect("saved"), RESOLVED);
        assert!(!fixture.root().join("src/a.txt").exists(), "side {deleted}");
        assert_eq!(git_stages(&fixture, "src/a.txt"), []);
        assert_eq!(git_stages(&fixture, "clean.txt"), [Stage::Unconflicted]);
        // The other side, taken after that save in the same merge, puts the file back.
        let saved = taking(&mut opened, 1 - deleted).save(&opened.destination, None);
        assert_eq!(saved.expect("saved again"), RESOLVED);
        assert_eq!(std::fs::read(fixture.root().join("src/a.txt")).expect("a file"), on_disk);
        assert_eq!(git_stages(&fixture, "src/a.txt"), [Stage::Unconflicted]);
    }
}

#[test]
fn a_save_with_markers_after_a_deletion_puts_the_stages_back() {
    use gix::index::entry::Stage;
    use merge_core::document::{Command, OutputEnding};
    let (fixture, _) = git_stopped(&[], &[("a.txt", files([Some(BASE), Some(LEFT), None]))]);
    fixture.write("a.txt", LEFT);
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    let mut opened = loaded.open(MergeOptions::default()).expect("it aligns");
    taking(&mut opened, 1).save(&opened.destination, None).expect("saved");
    opened.doc.apply(Command::Undo).expect("the pick is undone");
    let written = EncodedOutput::new(&opened.doc, OutputEnding::Keep)
        .expect("it encodes")
        .save(&opened.destination, None)
        .expect("saved with markers");
    assert_eq!(
        written,
        merge_session::Written { code: ExitCode::Conflicts, recorded: Recorded::Held }
    );
    assert_eq!(git_stages(&fixture, "a.txt"), [Stage::Base, Stage::Ours]);
}

#[test]
fn a_file_added_to_the_index_after_a_deletion_is_left_alone() {
    let (fixture, _) = git_stopped(&[], &[("a.txt", files([Some(BASE), Some(LEFT), None]))]);
    fixture.write("a.txt", LEFT);
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    let mut opened = loaded.open(MergeOptions::default()).expect("it aligns");
    let deletion = taking(&mut opened, 1);
    deletion.save(&opened.destination, None).expect("saved");
    // `git add a.txt` in another terminal.
    fixture.stage(&[("a.txt", RIGHT)]);
    let written = deletion.save(&opened.destination, None).expect("saved again");
    assert_eq!(written.recorded, Recorded::LeftAlone);
    assert_eq!(git_stages(&fixture, "a.txt"), [gix::index::entry::Stage::Unconflicted]);
}

/// Check that `deletion`, saved after another program resolved the conflict and left `NEWER` in
/// the file, is refused and changes neither the file nor the index.
fn assert_newer_file_stays(
    fixture: &vcs_git::testing::Fixture,
    opened: &merge_session::resolve::Opened,
    deletion: &EncodedOutput,
) {
    use gix::index::entry::Stage;
    use merge_session::SaveError;
    use vcs::VcsError;
    let error = deletion.save(&opened.destination, None).expect_err("the conflict is gone");
    assert!(
        matches!(&error, SaveError::Delete { path, source: VcsError::ConflictMoved } if path == "a.txt"),
        "{error:?}"
    );
    assert_eq!(std::fs::read(fixture.root().join("a.txt")).expect("the file stays"), NEWER);
    assert_eq!(git_stages(fixture, "a.txt"), [Stage::Unconflicted]);
}

const NEWER: &[u8] = b"newer\n";

#[test]
fn a_deletion_keeps_a_file_resolved_outside_triad() {
    let (fixture, _) = git_stopped(&[], &[("a.txt", files([Some(BASE), Some(LEFT), None]))]);
    fixture.write("a.txt", LEFT);
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    let mut opened = loaded.open(MergeOptions::default()).expect("it aligns");
    let deletion = taking(&mut opened, 1);
    // `git add a.txt` in another terminal, then an edit that git has not seen.
    fixture.stage(&[("a.txt", RIGHT)]);
    fixture.write("a.txt", NEWER);
    assert_newer_file_stays(&fixture, &opened, &deletion);
}

#[test]
fn a_second_deletion_keeps_a_file_added_after_the_first() {
    let (fixture, _) = git_stopped(&[], &[("a.txt", files([Some(BASE), Some(LEFT), None]))]);
    fixture.write("a.txt", LEFT);
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    let mut opened = loaded.open(MergeOptions::default()).expect("it aligns");
    let deletion = taking(&mut opened, 1);
    deletion.save(&opened.destination, None).expect("saved");
    fixture.stage(&[("a.txt", RIGHT)]);
    fixture.write("a.txt", NEWER);
    assert_newer_file_stays(&fixture, &opened, &deletion);
}

/// The conflict of `a.txt`, changed to `LEFT` and deleted, with `on_disk` in the file as triad
/// opens it, and the output that takes the deletion.
fn deletion_over(
    on_disk: &[u8],
) -> (vcs_git::testing::Fixture, merge_session::resolve::Opened, EncodedOutput) {
    let (fixture, _) = git_stopped(&[], &[("a.txt", files([Some(BASE), Some(LEFT), None]))]);
    fixture.write("a.txt", on_disk);
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    let mut opened = loaded.open(MergeOptions::default()).expect("it aligns");
    let deletion = taking(&mut opened, 1);
    (fixture, opened, deletion)
}

/// Check that `deletion` is refused while the file holds `NEWER`, which git has not stored, and
/// goes in once the user deletes the file.
fn assert_unstored_file_stays(
    fixture: &vcs_git::testing::Fixture,
    opened: &merge_session::resolve::Opened,
    deletion: &EncodedOutput,
) {
    use merge_session::SaveError;
    use vcs::VcsError;
    let stages = git_stages(fixture, "a.txt");
    let error = deletion.save(&opened.destination, None).expect_err("the file holds new work");
    assert!(
        matches!(&error, SaveError::Delete { path, source: VcsError::UnstoredFile } if path == "a.txt"),
        "{error:?}"
    );
    assert_eq!(std::fs::read(fixture.root().join("a.txt")).expect("the file stays"), NEWER);
    assert_eq!(git_stages(fixture, "a.txt"), stages);
    std::fs::remove_file(fixture.root().join("a.txt")).expect("deleted by hand");
    assert_eq!(deletion.save(&opened.destination, None).expect("saved"), RESOLVED);
    assert_eq!(git_stages(fixture, "a.txt"), []);
}

#[test]
fn a_deletion_keeps_an_unstaged_edit_made_after_the_conflict_opened() {
    let (fixture, opened, deletion) = deletion_over(LEFT);
    fixture.write("a.txt", NEWER);
    assert_unstored_file_stays(&fixture, &opened, &deletion);
}

#[test]
fn a_deletion_keeps_an_unstaged_edit_made_before_the_conflict_opened() {
    let (fixture, opened, deletion) = deletion_over(NEWER);
    assert_unstored_file_stays(&fixture, &opened, &deletion);
}

#[test]
fn a_second_deletion_keeps_a_file_written_again_and_not_staged() {
    let (fixture, opened, deletion) = deletion_over(LEFT);
    deletion.save(&opened.destination, None).expect("saved");
    fixture.write("a.txt", NEWER);
    assert_unstored_file_stays(&fixture, &opened, &deletion);
}

/// `opened` with its last pick undone, saved with markers.
fn save_markers(opened: &mut merge_session::resolve::Opened) {
    use merge_core::document::{Command, OutputEnding};
    opened.doc.apply(Command::Undo).expect("the pick is undone");
    let written = EncodedOutput::new(&opened.doc, OutputEnding::Keep)
        .expect("it encodes")
        .save(&opened.destination, None)
        .expect("saved with markers");
    assert_eq!(written.code, ExitCode::Conflicts);
}

#[test]
fn a_deletion_removes_markers_that_the_same_merge_wrote() {
    let (fixture, mut opened, deletion) = deletion_over(LEFT);
    save_markers(&mut opened);
    assert_eq!(deletion.save(&opened.destination, None).expect("saved"), RESOLVED);
    assert!(!fixture.root().join("a.txt").exists());
}

#[test]
fn a_deletion_keeps_an_edit_made_after_a_save_with_markers() {
    let (fixture, mut opened, deletion) = deletion_over(LEFT);
    save_markers(&mut opened);
    fixture.write("a.txt", NEWER);
    assert_unstored_file_stays(&fixture, &opened, &deletion);
}

#[test]
fn a_deletion_removes_a_file_whose_line_endings_git_converted() {
    let (fixture, opened, deletion) = deletion_over(LEFT);
    fixture.write(".gitattributes", b"*.txt text eol=crlf\n");
    let crlf = String::from_utf8_lossy(LEFT).replace('\n', "\r\n");
    fixture.write("a.txt", crlf.as_bytes());
    assert_eq!(deletion.save(&opened.destination, None).expect("saved"), RESOLVED);
    assert!(!fixture.root().join("a.txt").exists());
}

#[test]
fn a_deletion_keeps_an_edit_that_a_clean_filter_removes() {
    use merge_session::SaveError;
    use vcs::VcsError;
    let (fixture, opened, deletion) = deletion_over(LEFT);
    fixture.append_config("[filter \"notes\"]\n\tclean = \"sed '/^NOTE/d'\"\n\tsmudge = cat\n");
    fixture.write(".gitattributes", b"a.txt filter=notes\n");
    let noted = [LEFT, b"NOTE keep me\n"].concat();
    fixture.write("a.txt", &noted);
    let error = deletion.save(&opened.destination, None).expect_err("git has no copy of the note");
    assert!(
        matches!(&error, SaveError::Delete { path, source: VcsError::UnstoredFile } if path == "a.txt"),
        "{error:?}"
    );
    assert_eq!(on_disk(&fixture, "a.txt"), noted);
    // Without the note, the file is what git checks out.
    fixture.write("a.txt", LEFT);
    assert_eq!(deletion.save(&opened.destination, None).expect("saved"), RESOLVED);
    assert!(!fixture.root().join("a.txt").exists());
}

#[test]
fn an_empty_result_of_two_files_stays_a_file() {
    use gix::index::entry::Stage;
    let (fixture, _) = git_stopped(&[], &[("a.txt", files([Some(BASE), Some(LEFT), Some(b"")]))]);
    let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
    let mut opened = loaded.open(MergeOptions::default()).expect("it aligns");
    let saved = taking(&mut opened, 1).save(&opened.destination, None);
    assert_eq!(saved.expect("saved"), RESOLVED);
    assert_eq!(on_disk(&fixture, "a.txt"), b"");
    assert_eq!(git_stages(&fixture, "a.txt"), [Stage::Unconflicted]);
}

#[test]
fn a_side_deleted_against_an_empty_file_is_refused_since_both_read_as_no_text() {
    for empty in [&b""[..], b"\xEF\xBB\xBF"] {
        let (fixture, _) = git_stopped(&[], &[("a.txt", files([Some(BASE), Some(empty), None]))]);
        fixture.write("a.txt", empty);
        let error = load(fixture.root().as_std_path(), Path::new("a.txt")).expect_err("no text");
        assert!(
            matches!(&error, ResolveError::EmptyOrDeleted(path) if path == "a.txt"),
            "{error:?}"
        );
        assert!(error.is_refusal());
    }
}

#[test]
fn a_file_opened_from_its_markers_alone_has_no_record() {
    let (fixture, _) = git_stopped(&[("clean.txt", b"c\n")], &[]);
    fixture.write("clean.txt", b"<<<<<<< l\nleft\n=======\nright\n>>>>>>> r\n");
    let loaded =
        load(fixture.root().as_std_path(), Path::new("clean.txt")).expect("the markers load");
    assert!(loaded.destination.record().is_none(), "{:?}", loaded.destination);
}

mod jj_repo {
    use super::*;
    use merge_core::document::Output;
    use merge_core::text::Text;
    use merge_session::resolve::{ConflictPair, ResolvedMerge};
    use vcs_jj::testing::{Held, Op};

    const SNAPSHOT: &str = "snapshot working copy";

    #[test]
    fn loading_snapshots_unrecorded_edits_in_one_operation_and_a_save_in_another() {
        let fixture = jj_on_disk(LEFT, RIGHT);
        fixture.write("b.txt", b"new\n");
        let before = fixture.operations().len();
        let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
        let ops = fixture.operations();
        assert_eq!(ops.len(), before + 1);
        assert_eq!(ops[0], Op { description: SNAPSHOT.to_owned(), is_snapshot: true });
        assert_eq!(fixture.held_at(0, "b.txt"), Held::File(b"new\n".to_vec()));
        fixture.write("a.txt", b"merged\n");
        let record = loaded.destination.record().cloned().expect("jj holds the conflict");
        record.saved(ExitCode::Resolved).expect("the save is recorded");
        let ops = fixture.operations();
        assert_eq!(ops.len(), before + 2);
        assert_eq!(
            ops[0],
            Op { description: "save a.txt in triad".to_owned(), is_snapshot: false }
        );
        assert_eq!(fixture.held_at(0, "a.txt"), Held::File(b"merged\n".to_vec()));
        assert_eq!(fixture.held_at(1, "a.txt"), Held::Conflict);
    }

    #[test]
    fn loading_an_unchanged_working_copy_writes_no_operation() {
        let fixture = jj_on_disk(LEFT, RIGHT);
        let before = fixture.operations();
        load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
        assert_eq!(fixture.operations(), before);
    }

    /// The run's repository at `fixture`'s root, with jj's default config.
    fn run_at(fixture: &vcs_jj::testing::Fixture) -> RunRepository {
        Discovery::new(ConfigEnv::default()).find([fixture.root().as_std_path()])
    }

    #[test]
    fn a_load_after_the_list_reads_at_the_lists_snapshot_without_a_scan() {
        let fixture = jj_on_disk(LEFT, RIGHT);
        let root = fixture.root().as_std_path();
        let mut run = run_at(&fixture);
        resolve::conflicted(&mut run).expect("listed");
        // An edit after the list: a scan would take it in, in an operation of its own.
        fixture.write("b.txt", b"new\n");
        let before = fixture.operations();
        let loaded =
            resolve::load(&mut run, root, Path::new("a.txt"), Snapshot::Taken).expect("it loads");
        assert_eq!(fixture.operations(), before, "no scan");
        assert_eq!(texts(&loaded), (vec!["left\n", "right\n"], vec!["a\n"]));
        // Taking the snapshot scans and takes the edit in.
        resolve::load(&mut run, root, Path::new("a.txt"), Snapshot::Take).expect("it loads");
        assert_eq!(fixture.operations().len(), before.len() + 1);
        assert_eq!(fixture.held_at(0, "b.txt"), Held::File(b"new\n".to_vec()));
    }

    #[test]
    fn a_save_recorded_in_the_run_leaves_its_repository_current() {
        let fixture = jj_on_disk(LEFT, RIGHT);
        let root = fixture.root().as_std_path();
        let mut run = run_at(&fixture);
        resolve::conflicted(&mut run).expect("listed");
        let loaded =
            resolve::load(&mut run, root, Path::new("a.txt"), Snapshot::Taken).expect("it loads");
        fixture.write("a.txt", b"merged\n");
        let record = loaded.destination.record().cloned().expect("jj holds the conflict");
        record.saved_in(&mut run, ExitCode::Resolved).expect("the save is recorded");
        assert_eq!(
            fixture.operations()[0],
            Op { description: "save a.txt in triad".to_owned(), is_snapshot: false }
        );
        // The run reads at the save's operation without another snapshot.
        let open = run.require().expect("open");
        assert_eq!(open.conflicts().expect("listed"), Vec::<Utf8PathBuf>::new());
    }

    #[test]
    fn a_save_of_markers_jj_holds_as_text_is_snapshotted() {
        // jj holds no conflict at the path: its markers are text. A save writes the working
        // copy all the same, so jj's `@` takes it in, resolved or not.
        use merge_core::document::{Command, OutputEnding, PickScope};
        use merge_core::merge3::Source;
        for resolve in [false, true] {
            let fixture = vcs_jj::testing::Fixture::new();
            fixture.commit("clean", &[("clean.txt", b"c\n")]);
            fixture.check_out_to_disk();
            let markers = GIT_MARKERS;
            fixture.write("clean.txt", markers);
            let loaded =
                load(fixture.root().as_std_path(), Path::new("clean.txt")).expect("it loads");
            assert_eq!(fixture.held_at(0, "clean.txt"), Held::File(markers.to_vec()));
            let mut opened = loaded.open(merge_core::document::MergeOptions::default()).unwrap();
            if resolve {
                let sources = vec![Source::Side(0)];
                opened
                    .doc
                    .apply(Command::PickAll { scope: PickScope::Unresolved, sources })
                    .unwrap();
            }
            let before = fixture.operations().len();
            let written = EncodedOutput::new(&opened.doc, OutputEnding::Keep)
                .unwrap()
                .save(&opened.destination, None)
                .expect("the save is written and recorded");
            let code = if resolve { ExitCode::Resolved } else { ExitCode::Conflicts };
            assert_eq!(written, merge_session::Written { code, recorded: Recorded::Held });
            let on_disk = std::fs::read(fixture.root().join("clean.txt")).expect("written");
            assert_ne!(on_disk, markers, "resolved: {resolve}");
            assert_eq!(fixture.operations().len(), before + 1, "resolved: {resolve}");
            assert_eq!(
                fixture.operations()[0],
                Op { description: "save clean.txt in triad".to_owned(), is_snapshot: false },
                "resolved: {resolve}"
            );
            assert_eq!(fixture.held_at(0, "clean.txt"), Held::File(on_disk), "resolved: {resolve}");
        }
    }

    #[test]
    fn a_cancelled_jj_run_records_nothing() {
        let fixture = jj_on_disk(LEFT, RIGHT);
        let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
        let before = fixture.operations();
        fixture.write("a.txt", b"merged\n");
        let record = loaded.destination.record().cloned().expect("jj holds the conflict");
        record.saved(ExitCode::Cancelled).expect("nothing to record");
        assert_eq!(fixture.operations(), before);
    }

    #[test]
    fn a_jj_conflict_loads_its_terms_labelled_by_jj() {
        for (fixture, kind) in [
            (vcs_jj::testing::Fixture::colocated(), "jj colocated"),
            (vcs_jj::testing::Fixture::internal(), "jj internal"),
        ] {
            let [base, left, right] = jj_conflict(&fixture);
            let loaded = load(fixture.root().as_std_path(), Path::new("a.txt"))
                .unwrap_or_else(|e| panic!("{kind}: {e}"));
            assert_eq!(texts(&loaded), (vec!["left\n", "right\n"], vec!["a\n"]), "{kind}");
            assert_eq!(loaded.labels, labels(&[&left, &right], &[&base]), "{kind}");
            assert_eq!(loaded.repo, Some(RepoKind::Jj), "{kind}");
        }
    }

    #[test]
    fn a_three_sided_jj_conflict_loads_three_sides_and_two_bases_in_order() {
        let fixture = vcs_jj::testing::Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("a.txt", BASE)]);
        let sides: [&[u8]; 3] = [b"one\n", b"two\n", b"three\n"];
        let commits = sides.map(|bytes| fixture.commit_on(&[&base], "side", &[("a.txt", bytes)]));
        fixture.check_out(&commits.each_ref());
        fixture.check_out_to_disk();
        let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
        assert_eq!(texts(&loaded), (vec!["one\n", "two\n", "three\n"], vec!["a\n", "a\n"]));
        let side = |c| jj_label(c, "side");
        assert_eq!(
            loaded.labels,
            labels(
                &[&side(&commits[0]), &side(&commits[1]), &side(&commits[2])],
                &[&jj_label(&base, "base"), &jj_label(&base, "base")]
            )
        );
    }

    #[test]
    fn a_jj_file_with_jj_markers_opens_from_them() {
        let fixture = vcs_jj::testing::Fixture::new();
        fixture.commit("one", &[("a.txt", BASE)]);
        fixture.check_out_to_disk();
        fixture.write(
            "a.txt",
            b"<<<<<<< conflict 1 of 1\n%%%%%%% diff from: b\n\\\\\\\\\\\\\\        to: l\n-a\n+left\n\
              +++++++ r\nright\n>>>>>>> conflict 1 of 1 ends\n",
        );
        let loaded =
            load(fixture.root().as_std_path(), Path::new("a.txt")).expect("the markers load");
        assert_eq!(texts(&loaded), (vec!["left\n", "right\n"], vec!["a\n"]));
        assert_eq!(loaded.labels, labels(&["l", "r"], &["b"]));
        assert_eq!(loaded.repo, Some(RepoKind::Jj));
    }

    #[test]
    fn from_outside_any_repository_jjs_checks_still_hold() {
        let outer = tempfile::tempdir().expect("a temporary directory");
        let outer_root = Utf8Path::from_path(outer.path()).expect("UTF-8");
        let fixture = vcs_jj::testing::Fixture::new_in(outer_root);
        fixture.three_way("a.txt", [BASE, b"<<<<<<< left\n", RIGHT]);
        fixture.check_out_to_disk();
        let into = fixture
            .root()
            .strip_prefix(outer_root)
            .expect("the repository is inside")
            .join("a.txt");
        let loaded = load(outer.path(), into.as_std_path()).expect("the conflict loads");
        assert_eq!(loaded.repo, Some(RepoKind::Jj));
        // A marker-like run of 7 makes jj's markers 7 + 4.
        assert_eq!(loaded.marker_length, Some(11));
        // jj's snapshot takes the resolution in, so the path is clean.
        fixture.write("a.txt", b"resolved by hand, not yet seen by jj\n");
        let error = load(outer.path(), into.as_std_path()).expect_err("resolved by hand");
        assert!(
            matches!(&error, ResolveError::NotConflicted(path) if path == "a.txt"),
            "{error:?}"
        );
    }

    #[test]
    fn a_jj_file_as_jj_wrote_it_loads_with_jjs_marker_length() {
        let fixture = jj_on_disk(LEFT, RIGHT);
        let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
        assert_eq!(texts(&loaded), (vec!["left\n", "right\n"], vec!["a\n"]));
        assert_eq!(loaded.marker_length, Some(7));
        let longer = jj_on_disk(b"<<<<<<< left\n", RIGHT);
        let loaded = load(longer.root().as_std_path(), Path::new("a.txt")).expect("it loads");
        // A marker-like run of 7 makes jj's markers 7 + 4.
        assert_eq!(loaded.marker_length, Some(11));
    }

    #[test]
    fn a_jj_file_resolved_by_hand_since_jjs_snapshot_is_clean() {
        let fixture = jj_on_disk(LEFT, RIGHT);
        fixture.write("a.txt", b"resolved by hand, not yet seen by jj\n");
        let error =
            load(fixture.root().as_std_path(), Path::new("a.txt")).expect_err("resolved by hand");
        assert!(
            matches!(&error, ResolveError::NotConflicted(path) if path == "a.txt"),
            "{error:?}"
        );
        assert_eq!(error.to_string(), "a.txt is not conflicted");
    }

    #[test]
    fn a_jj_file_checked_out_from_another_conflict_is_refused() {
        let fixture = vcs_jj::testing::Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("a.txt", BASE)]);
        let left = fixture.commit_on(&[&base], "left", &[("a.txt", LEFT)]);
        let right = fixture.commit_on(&[&base], "right", &[("a.txt", RIGHT)]);
        let other = fixture.commit_on(&[&base], "other", &[("a.txt", b"other\n")]);
        fixture.check_out(&[&left, &right]);
        fixture.check_out_to_disk();
        fixture.check_out(&[&left, &other]);
        let operations = fixture.operations();
        let error =
            load(fixture.root().as_std_path(), Path::new("a.txt")).expect_err("a stale file");
        // The snapshot refuses the stale working copy before writing anything.
        let root = canonical(fixture.root());
        assert!(
            matches!(&error, ResolveError::Vcs(VcsError::StaleWorkspace(at)) if *at == root),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            format!(
                "the working copy at {root} is stale; run jj workspace update-stale and try again"
            )
        );
        assert_eq!(fixture.operations(), operations);
    }

    #[test]
    fn after_git_checks_out_one_side_jj_imports_it_and_the_file_is_clean() {
        let fixture = vcs_jj::testing::Fixture::colocated();
        let [_, _, right] = fixture.three_way("a.txt", [BASE, LEFT, RIGHT]);
        fixture.check_out_to_disk();
        // jj points git's HEAD at the merge's first parent, left; `git checkout --detach
        // right` moves it.
        fixture.write(".git/HEAD", format!("{}\n", right.commit).as_bytes());
        fixture.write("a.txt", RIGHT);
        let error =
            load(fixture.root().as_std_path(), Path::new("a.txt")).expect_err("no conflict");
        assert!(
            matches!(&error, ResolveError::NotConflicted(path) if path == "a.txt"),
            "{error:?}"
        );
        assert_eq!(fixture.parent_ids(0), [right.commit]);
    }

    #[test]
    fn a_conflict_the_working_copy_holds_no_marker_length_for_takes_jjs_length() {
        // The file on disk holds jj's markers, 11 long; the working copy's record then loses
        // their length, as a recovered working copy's does.
        let fixture = jj_on_disk(b"<<<<<<< left\n", RIGHT);
        fixture.recover_working_copy();
        let cwd = fixture.root().as_std_path();
        let mut run =
            Discovery::new(ConfigEnv::default()).of_resolve(cwd, Some(Path::new("a.txt")));
        // A snapshot would read the markers back at jj's shortest length, 7, and take the
        // side's marker-like line for a marker; the read follows one instead.
        let loaded = resolve::load(&mut run, cwd, Path::new("a.txt"), Snapshot::Taken)
            .expect("the conflict loads");
        assert_eq!(texts(&loaded), (vec!["<<<<<<< left\n", "right\n"], vec!["a\n"]));
        // A marker-like run of 7 makes jj's markers 7 + 4 (spec §4.4, §1.2).
        assert_eq!(loaded.marker_length, Some(11));
    }

    #[test]
    fn a_marker_like_run_of_eight_in_a_term_gives_jjs_length_of_twelve() {
        let fixture = vcs_jj::testing::Fixture::new();
        fixture.three_way("a.txt", [BASE, b"|||||||| bar\n", RIGHT]);
        fixture.check_out_to_disk();
        let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
        // The longest marker-like run is 8, so jj chooses 8 + 4.
        assert_eq!(loaded.marker_length, Some(12));
    }

    /// `merge` of `left` and `right` conflicts in `a.txt`; `child` adds `b.txt`; the working
    /// copy sits on `child`, on disk.
    fn stacked() -> (vcs_jj::testing::Fixture, vcs_jj::testing::Committed) {
        stacked_with(LEFT, RIGHT)
    }

    fn stacked_with(
        left: &[u8],
        right: &[u8],
    ) -> (vcs_jj::testing::Fixture, vcs_jj::testing::Committed) {
        let fixture = vcs_jj::testing::Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("a.txt", BASE)]);
        let left = fixture.commit_on(&[&base], "left", &[("a.txt", left)]);
        let right = fixture.commit_on(&[&base], "right", &[("a.txt", right)]);
        let merge = fixture.commit_merged(&[&left, &right], "merge", &[]);
        let child = fixture.commit_merged(&[&merge], "child", &[("b.txt", b"b\n")]);
        fixture.check_out(&[&child]);
        fixture.check_out_to_disk();
        (fixture, merge)
    }

    /// Each descendant's conflicted paths before and after, parents first.
    fn effects(rewrite: &vcs_jj::Rewrite) -> Vec<(Vec<&str>, Vec<&str>)> {
        rewrite.rewritten.iter().map(|d| (strs(&d.before), strs(&d.after))).collect()
    }

    fn strs(paths: &[Utf8PathBuf]) -> Vec<&str> {
        paths.iter().map(|p| p.as_str()).collect()
    }

    fn at_commit(fixture: &vcs_jj::testing::Fixture, rev: &str) -> Loaded {
        resolve::load_at_commit(
            fixture.root().as_std_path(),
            rev,
            Path::new("a.txt"),
            &Discovery::new(ConfigEnv::default()),
        )
        .expect("it loads")
    }

    #[test]
    fn a_conflict_a_rebase_brought_back_carries_its_earlier_resolution() {
        let fixture = vcs_jj::testing::Fixture::new();
        let parent = fixture.commit_on(&[], "parent", &[("a.txt", b"1\n")]);
        let child = fixture.commit_on(&[&parent], "child", &[("a.txt", b"2\n")]);
        let parent = fixture.amend(&parent, &[("a.txt", b"3\n")]);
        let resolved = fixture.amend(&fixture.latest(&child), &[("a.txt", b"4\n")]);
        fixture.amend(&parent, &[("a.txt", b"5\n")]);
        let again = fixture.latest(&child);
        let earlier = merge_session::jj_native::earlier_resolutions(
            fixture.root(),
            &vcs::CommitId::new(again.commit.clone()),
            camino::Utf8Path::new("a.txt"),
            &Discovery::new(ConfigEnv::default()),
        )
        .expect("the earlier resolutions");
        let found: Vec<_> = earlier
            .iter()
            .map(|e| {
                (
                    content(e.conflict.sides()),
                    content(e.conflict.bases()),
                    e.resolved.content().to_owned(),
                    e.version.commit.as_str().to_owned(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [(vec!["3\n", "2\n"], vec!["1\n"], "4\n".to_owned(), resolved.commit.clone())]
        );
    }

    /// `child`, the working-copy commit, on `parent`; `parent` rewritten so `child`
    /// conflicts, `child` resolved as `4\n`, then `parent` rewritten again so `child`
    /// conflicts once more. The resolving version.
    fn conflict_back_in_the_working_copy(fixture: &vcs_jj::testing::Fixture) -> String {
        let parent = fixture.commit_on(&[], "parent", &[("a.txt", b"1\n")]);
        let child = fixture.commit_on(&[&parent], "child", &[("a.txt", b"2\n")]);
        fixture.edit(&child);
        let parent = fixture.amend(&parent, &[("a.txt", b"3\n")]);
        let resolved = fixture.amend(&fixture.latest(&child), &[("a.txt", b"4\n")]);
        fixture.amend(&parent, &[("a.txt", b"5\n")]);
        fixture.check_out_to_disk();
        resolved.commit
    }

    /// The merge of the conflict in `pair`'s conflicted version with the resolutions its
    /// resolved version holds.
    fn resolved_merge(
        fixture: &vcs_jj::testing::Fixture,
        pair: &ConflictPair,
    ) -> Result<ResolvedMerge, ResolveError> {
        resolve::load_resolved(
            fixture.root().join("a.txt").as_std_path(),
            pair,
            merge_core::document::MergeOptions::default(),
            &Discovery::new(ConfigEnv::default()),
        )
    }

    /// `a.txt` conflicted in the working-copy commit, a merge of `left` and `right` over
    /// `base`, one conflict between unchanged first and last lines; and a commit on the same
    /// parents holding `resolved` there, or no file without it.
    fn conflict_and_resolution(
        fixture: &vcs_jj::testing::Fixture,
        resolved: Option<&[u8]>,
    ) -> ConflictPair {
        let [_, left, right] =
            fixture.three_way("a.txt", [b"a\nb\nc\n", b"a\nL\nc\n", b"a\nR\nc\n"]);
        let conflicted = vcs::CommitId::new(fixture.working_copy_id());
        let files: Vec<(&str, &[u8])> = resolved.map(|text| ("a.txt", text)).into_iter().collect();
        let resolved = fixture.commit_on(&[&left, &right], "resolved", &files);
        ConflictPair::Commits { conflicted, resolved: vcs::CommitId::new(resolved.commit) }
    }

    #[test]
    fn a_conflicted_version_merges_with_the_resolution_the_next_version_holds() {
        let fixture = vcs_jj::testing::Fixture::new();
        let pair = conflict_and_resolution(&fixture, Some(b"a\nLR\nc\n"));
        let merged = resolved_merge(&fixture, &pair).expect("it loads");
        assert_eq!(merged.doc.output(), Output::Resolved("a\nLR\nc\n".to_owned()));
        assert_eq!(merged.doc.unresolved(), 0);
    }

    #[test]
    fn a_conflict_whose_neighbour_the_resolution_changed_stays_unresolved() {
        let fixture = vcs_jj::testing::Fixture::new();
        let pair = conflict_and_resolution(&fixture, Some(b"A\nLR\nc\n"));
        let merged = resolved_merge(&fixture, &pair).expect("it loads");
        assert_eq!(merged.doc.unresolved(), 1);
        assert!(matches!(merged.doc.output(), Output::Conflicted(_)));
    }

    #[test]
    fn the_conflict_a_rebase_leaves_on_an_interdiff_s_old_side_merges_with_the_new_file() {
        let fixture = vcs_jj::testing::Fixture::new();
        let parent = fixture.commit_on(&[], "parent", &[("a.txt", b"1\n")]);
        let child = fixture.commit_on(&[&parent], "child", &[("a.txt", b"2\n")]);
        fixture.amend(&parent, &[("a.txt", b"3\n")]);
        let resolved = fixture.amend(&fixture.latest(&child), &[("a.txt", b"4\n")]);
        let mut repo = fixture.open().with_config(ConfigEnv::default());
        let interdiff = repo.interdiff(&child.commit, &resolved.commit).expect("the interdiff");
        let merged = resolved_merge(&fixture, &ConflictPair::Interdiff(Box::new(interdiff)))
            .expect("it loads");
        let sides: Vec<_> = merged.doc.inputs().sides().iter().map(Text::content).collect();
        assert_eq!(sides, ["3\n", "2\n"], "the rebased old side's conflict");
        assert_eq!(merged.doc.output(), Output::Resolved("4\n".to_owned()));
    }

    /// `diff a.txt` on [`conflict_and_resolution`]'s working copy, whose left side, the
    /// parents' merge, holds the conflict.
    fn conflict_beside_the_working_copy(fixture: &vcs_jj::testing::Fixture) -> vcs::RevSpec {
        fixture.three_way("a.txt", [b"a\nb\nc\n", b"a\nL\nc\n", b"a\nR\nc\n"]);
        fixture.check_out_to_disk();
        let path = fixture.root().join("a.txt");
        let diff = merge_session::native::load(
            &mut RunRepository::of_file(path.as_std_path()),
            path.as_std_path(),
            None,
        )
        .expect("the sides load");
        diff.conflict.expect("the left side is the parents' conflict")
    }

    #[test]
    fn a_conflict_at_a_revision_merges_with_the_text_the_right_side_holds() {
        let fixture = vcs_jj::testing::Fixture::new();
        let conflicted = conflict_beside_the_working_copy(&fixture);
        let resolved = merge_core::text::Text::from_utf8("a\nLR\nc\n".to_owned());
        let pair = ConflictPair::Text { conflicted, resolved };
        let merged = resolved_merge(&fixture, &pair).expect("it loads");
        assert_eq!(merged.doc.output(), Output::Resolved("a\nLR\nc\n".to_owned()));
    }

    #[test]
    fn a_revision_without_a_conflict_at_the_path_is_refused() {
        let fixture = vcs_jj::testing::Fixture::new();
        conflict_beside_the_working_copy(&fixture);
        fixture.write("a.txt", b"a\nLR\nc\n");
        fixture.commit("resolved", &[("a.txt", b"a\nLR\nc\n")]);
        let pair = ConflictPair::Text {
            conflicted: vcs::RevSpec::Expr("@-".to_owned()),
            resolved: merge_core::text::Text::from_utf8("a\nLR\nc\n".to_owned()),
        };
        let refused = resolved_merge(&fixture, &pair);
        assert!(
            matches!(&refused, Err(ResolveError::NotConflicted(path)) if path == "a.txt"),
            "{refused:?}"
        );
    }

    #[test]
    fn a_version_with_no_conflict_at_the_path_is_refused() {
        let fixture = vcs_jj::testing::Fixture::new();
        let ConflictPair::Commits { resolved, .. } =
            conflict_and_resolution(&fixture, Some(b"a\nLR\nc\n"))
        else {
            panic!("a pair of commits");
        };
        let pair = ConflictPair::Commits { conflicted: resolved.clone(), resolved };
        let refused = resolved_merge(&fixture, &pair);
        assert!(
            matches!(&refused, Err(ResolveError::NotConflicted(path)) if path == "a.txt"),
            "{refused:?}"
        );
    }

    #[test]
    fn a_later_version_still_conflicted_is_refused() {
        let fixture = vcs_jj::testing::Fixture::new();
        let ConflictPair::Commits { conflicted, .. } = conflict_and_resolution(&fixture, None)
        else {
            panic!("a pair of commits");
        };
        let pair = ConflictPair::Commits { conflicted: conflicted.clone(), resolved: conflicted };
        let refused = resolved_merge(&fixture, &pair);
        assert!(
            matches!(&refused, Err(ResolveError::StillConflicted(path)) if path == "a.txt"),
            "{refused:?}"
        );
    }

    #[test]
    fn a_later_version_without_the_file_is_refused() {
        let fixture = vcs_jj::testing::Fixture::new();
        let pair = conflict_and_resolution(&fixture, None);
        let refused = resolved_merge(&fixture, &pair);
        assert!(
            matches!(&refused, Err(ResolveError::NoResolvedFile(path)) if path == "a.txt"),
            "{refused:?}"
        );
    }

    /// The conflict `commit` stores at `a.txt`, on its own.
    fn stored_merge(
        fixture: &vcs_jj::testing::Fixture,
        commit: &vcs::CommitId,
    ) -> Result<ResolvedMerge, ResolveError> {
        stored_merge_with(fixture, commit, |_| None)
    }

    /// [`stored_merge`], with the labels that `numbered` gives.
    fn stored_merge_with(
        fixture: &vcs_jj::testing::Fixture,
        commit: &vcs::CommitId,
        numbered: impl Fn(&str) -> Option<NumberedLabel>,
    ) -> Result<ResolvedMerge, ResolveError> {
        resolve::load_stored(
            fixture.root().join("a.txt").as_std_path(),
            commit,
            merge_core::document::MergeOptions::default(),
            &Discovery::new(ConfigEnv::default()),
            numbered,
        )
    }

    #[test]
    fn a_stored_conflict_opens_on_its_own_with_every_region_unresolved() {
        let fixture = vcs_jj::testing::Fixture::new();
        let ConflictPair::Commits { conflicted, .. } = conflict_and_resolution(&fixture, None)
        else {
            panic!("a pair of commits");
        };
        let merged = stored_merge(&fixture, &conflicted).expect("it loads");
        let sides: Vec<_> = merged.doc.inputs().sides().iter().map(Text::content).collect();
        assert_eq!(sides, ["a\nL\nc\n", "a\nR\nc\n"]);
        let bases: Vec<_> = merged.doc.inputs().bases().iter().map(Text::content).collect();
        assert_eq!(bases, ["a\nb\nc\n"]);
        assert_eq!(merged.doc.unresolved(), 1);
        assert_eq!(merged.path, "a.txt");
    }

    /// Spec §7.5.7: the title of a pane has the number of the copy that it shows. A side that
    /// no copy gives does not change the titles and numbers of the others, at any place.
    #[test]
    fn a_side_that_no_copy_gives_leaves_the_numbers_of_the_others() {
        let fixture = vcs_jj::testing::Fixture::new();
        let ConflictPair::Commits { conflicted, .. } = conflict_and_resolution(&fixture, None)
        else {
            panic!("a pair of commits");
        };
        let stored = stored_merge(&fixture, &conflicted).expect("it loads");
        let label = |side| stored.doc.labels().side(side).expect("jj labels each side").to_owned();
        let jj = [label(0), label(1)];
        for copy in [0, 1] {
            let number = |label: &str| {
                (label == jj[copy]).then(|| NumberedLabel { text: "/7 copy".to_owned(), offset: 7 })
            };
            let merged = stored_merge_with(&fixture, &conflicted, number).expect("it loads");
            let labels = merged.doc.labels();
            let other = 1 - copy;
            assert_eq!((labels.side(copy), labels.copy_number(copy)), (Some("/7 copy"), Some(7)));
            assert_eq!(
                (labels.side(other), labels.copy_number(other)),
                (Some(jj[other].as_str()), None)
            );
        }
    }

    #[test]
    fn a_commit_without_a_stored_conflict_at_the_path_is_refused() {
        let fixture = vcs_jj::testing::Fixture::new();
        let ConflictPair::Commits { resolved, .. } =
            conflict_and_resolution(&fixture, Some(b"a\nLR\nc\n"))
        else {
            panic!("a pair of commits");
        };
        let refused = stored_merge(&fixture, &resolved);
        assert!(
            matches!(&refused, Err(ResolveError::NotConflicted(path)) if path == "a.txt"),
            "{refused:?}"
        );
    }

    #[test]
    fn a_working_copy_conflict_finds_its_earlier_resolutions_in_the_working_copy_s_evolog() {
        let fixture = vcs_jj::testing::Fixture::new();
        let resolved = conflict_back_in_the_working_copy(&fixture);
        let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
        let source = loaded.destination.earlier_source(loaded.repo).expect("a jj conflict");
        let found: Vec<_> = source
            .find()
            .expect("the earlier resolutions")
            .iter()
            .map(|e| (e.resolved.content().to_owned(), e.version.commit.as_str().to_owned()))
            .collect();
        assert_eq!(found, [("4\n".to_owned(), resolved)]);
    }

    #[test]
    fn a_conflict_read_from_a_commit_finds_its_earlier_resolutions_in_that_commit_s_evolog() {
        let fixture = vcs_jj::testing::Fixture::new();
        let resolved = conflict_back_in_the_working_copy(&fixture);
        // A new working-copy commit, so `@` holds another change.
        fixture.check_out(&[&fixture.working_copy_commit()]);
        let loaded = at_commit(&fixture, "@-");
        let source = loaded.destination.earlier_source(loaded.repo).expect("a jj conflict");
        let found = source.find().expect("the earlier resolutions");
        let commits: Vec<_> = found.iter().map(|e| e.version.commit.as_str().to_owned()).collect();
        assert_eq!(commits, [resolved]);
    }

    #[test]
    fn resolve_at_a_revision_carries_each_parent_s_conflict_at_the_path() {
        let (fixture, merge) = stacked();
        let child = at_commit(&fixture, &format!("{}+", merge.commit));
        let parents: Vec<_> =
            child.parents.iter().map(|p| (content(p.sides()), content(p.bases()))).collect();
        assert_eq!(parents, [(vec!["left\n", "right\n"], vec!["a\n"])]);
        // `merge`'s parents hold a.txt resolved.
        assert!(at_commit(&fixture, &merge.commit).parents.is_empty());
    }

    #[test]
    fn resolve_at_a_revision_takes_the_user_s_revset_aliases() {
        let (fixture, merge) = stacked();
        let dir = tempfile::tempdir().expect("a temporary directory");
        let config = dir.path().join("config.toml");
        let toml = format!("[revset-aliases]\n\"the_merge()\" = \"{}\"\n", merge.commit);
        std::fs::write(&config, toml).expect("the config is written");
        let environment = std::collections::HashMap::from([(
            "JJ_CONFIG".to_owned(),
            config.to_str().expect("UTF-8").to_owned(),
        )]);
        let loaded = resolve::load_at_commit(
            fixture.root().as_std_path(),
            "the_merge()",
            Path::new("a.txt"),
            &Discovery::new(ConfigEnv { environment, ..ConfigEnv::default() }),
        )
        .expect("the alias names the merge");
        assert_eq!(texts(&loaded), (vec!["left\n", "right\n"], vec!["a\n"]));
    }

    #[test]
    fn resolve_at_the_working_copy_takes_in_unrecorded_edits_first() {
        let fixture = jj_on_disk(LEFT, RIGHT);
        // Markers jj reads back as the conflict with its left side changed.
        fixture.write("a.txt", b"<<<<<<<\nLEFT\n|||||||\na\n=======\nright\n>>>>>>>\n");
        let before = fixture.operations().len();
        let loaded = at_commit(&fixture, "@");
        assert_eq!(texts(&loaded), (vec!["LEFT\n", "right\n"], vec!["a\n"]));
        let ops = fixture.operations();
        assert_eq!(ops.len(), before + 1);
        assert_eq!(ops[0], Op { description: SNAPSHOT.to_owned(), is_snapshot: true });
    }

    fn commit(destination: &Destination) -> resolve::InCommit {
        destination.in_commit().cloned().expect("a commit's conflict")
    }

    /// Previews and saves write nothing else.
    const DRY_RUN: bool = true;
    const WRITE: bool = false;

    #[test]
    fn a_preview_reports_a_resolution_and_writes_nothing() {
        let (fixture, merge) = stacked();
        let commit = commit(&at_commit(&fixture, &merge.commit).destination);
        let operations = fixture.operation_count();
        let rewrite = commit.write(RIGHT, DRY_RUN).expect("previewed");
        assert!(rewrite.resolved);
        assert!(!rewrite.written);
        // The child and the working copy on it inherit the conflict, and lose it with it.
        assert_eq!(effects(&rewrite), [(vec!["a.txt"], vec![]), (vec!["a.txt"], vec![])]);
        assert_eq!(fixture.held_in(&merge, "a.txt"), vcs_jj::testing::Held::Conflict);
        assert_eq!(fixture.operation_count(), operations);
    }

    /// The automatic merge of `a.txt` in `merge`, with its markers, and the commit that
    /// takes it.
    fn markers_in(
        fixture: &vcs_jj::testing::Fixture,
        merge: &vcs_jj::testing::Committed,
    ) -> (Vec<u8>, resolve::InCommit) {
        let opened = at_commit(fixture, &merge.commit)
            .open(merge_core::document::MergeOptions::default())
            .expect("labels fit");
        let markers = EncodedOutput::new(&opened.doc, merge_core::document::OutputEnding::Keep)
            .expect("UTF-8 holds every character");
        assert_eq!(markers.code(), ExitCode::Conflicts);
        (markers.bytes().to_vec(), commit(&opened.destination))
    }

    #[test]
    fn a_preview_of_changed_markers_keeps_the_descendants_conflicted() {
        let (fixture, merge) = stacked();
        let (markers, commit) = markers_in(&fixture, &merge);
        let text = String::from_utf8(markers).expect("UTF-8");
        let edited = text.replacen("\nleft\n", "\nleft edited\n", 1);
        assert_ne!(edited, text, "the left side is in the markers");
        let rewrite = commit.write(edited.as_bytes(), DRY_RUN).expect("previewed");
        assert!(!rewrite.resolved);
        assert_eq!(
            effects(&rewrite),
            [(vec!["a.txt"], vec!["a.txt"]), (vec!["a.txt"], vec!["a.txt"])]
        );
    }

    #[test]
    fn a_preview_of_the_held_conflicts_markers_rebases_nothing() {
        let (fixture, merge) = stacked();
        let (markers, commit) = markers_in(&fixture, &merge);
        let rewrite = commit.write(&markers, DRY_RUN).expect("previewed");
        // The markers read back as the conflict the commit holds: the write changes nothing
        // (spec §7.5.1).
        assert!(!rewrite.resolved);
        assert_eq!(effects(&rewrite), []);
    }

    #[test]
    fn a_preview_of_a_refined_conflicts_markers_rebases_nothing() {
        // Both sides add `shared`, which refinement splits off the conflict. The markers
        // still hold it in each side and not in the base, as the commit does.
        let (fixture, merge) = stacked_with(b"left\nshared\n", b"right\nshared\n");
        let options = merge_core::document::MergeOptions {
            semantics: merge_core::merge3::Semantics::Jj,
            ..merge_core::document::MergeOptions::default()
        };
        let opened = at_commit(&fixture, &merge.commit).open(options).expect("labels fit");
        assert_eq!(opened.doc.regions().len(), 2, "refined");
        let markers = EncodedOutput::new(&opened.doc, merge_core::document::OutputEnding::Keep)
            .unwrap()
            .bytes()
            .to_vec();
        let commit = commit(&opened.destination);
        assert_eq!(
            vcs_jj::testing::without_conflict_labels(
                &String::from_utf8(markers.clone()).expect("UTF-8")
            ),
            "<<<<<<<\nleft\nshared\n|||||||\na\n=======\nright\nshared\n>>>>>>>\n"
        );
        let rewrite = commit.write(&markers, DRY_RUN).expect("previewed");
        assert!(!rewrite.resolved);
        assert_eq!(effects(&rewrite), []);
    }

    #[test]
    fn a_save_into_a_commit_writes_the_encoded_result_there_and_no_file() {
        use merge_core::document::{Command, OutputEnding, PickScope};
        use merge_core::merge3::Source;
        let (fixture, merge) = stacked();
        let mut opened = at_commit(&fixture, &merge.commit)
            .open(merge_core::document::MergeOptions::default())
            .expect("labels fit");
        opened
            .doc
            .apply(Command::PickAll {
                scope: PickScope::Unresolved,
                sources: vec![Source::Side(0)],
            })
            .expect("left is an input");
        let code = EncodedOutput::new(&opened.doc, OutputEnding::Keep)
            .unwrap()
            .save(&opened.destination, None)
            .expect("written into the commit");
        assert_eq!(
            code,
            merge_session::Written { code: ExitCode::Resolved, recorded: Recorded::Held }
        );
        assert_eq!(
            fixture.held_in(&fixture.latest(&merge), "a.txt"),
            vcs_jj::testing::Held::File(LEFT.to_vec())
        );
        assert_eq!(opened.destination.file(), None);
    }

    /// `left` against a deletion of `a.txt`, merged in a commit under the working copy.
    fn deleted_right() -> (vcs_jj::testing::Fixture, vcs_jj::testing::Committed) {
        let fixture = vcs_jj::testing::Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("a.txt", BASE), ("k", b"k\n")]);
        let left = fixture.commit_on(&[&base], "left", &[("a.txt", LEFT), ("k", b"k\n")]);
        let right = fixture.commit_on(&[&base], "right", &[("k", b"k\n")]);
        let merge = fixture.commit_merged(&[&left, &right], "merge", &[]);
        fixture.check_out(&[&merge]);
        fixture.check_out_to_disk();
        (fixture, merge)
    }

    #[test]
    fn taking_the_deleted_side_removes_the_file_from_the_working_copy_commit() {
        use merge_core::document::{Command, OutputEnding};
        let (fixture, _) = deleted_right();
        let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
        let mut opened = loaded.open(MergeOptions::default()).expect("it aligns");
        let saved = taking(&mut opened, 1).save(&opened.destination, None);
        assert_eq!(saved.expect("saved"), RESOLVED);
        assert!(!fixture.root().join("a.txt").exists());
        assert_eq!(fixture.held_at(0, "a.txt"), Held::Absent);
        // Markers saved after it restore the conflict.
        opened.doc.apply(Command::Undo).expect("the pick is undone");
        EncodedOutput::new(&opened.doc, OutputEnding::Keep)
            .expect("it encodes")
            .save(&opened.destination, None)
            .expect("saved with markers");
        assert_eq!(fixture.held_at(0, "a.txt"), Held::Conflict);
    }

    #[test]
    fn a_deletion_first_records_what_another_program_left_in_the_file() {
        let (fixture, _) = deleted_right();
        let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
        let mut opened = loaded.open(MergeOptions::default()).expect("it aligns");
        fixture.write("a.txt", NEWER);
        taking(&mut opened, 1).save(&opened.destination, None).expect("saved");
        assert_eq!(fixture.held_at(0, "a.txt"), Held::Absent);
        assert_eq!(fixture.held_at(1, "a.txt"), Held::File(NEWER.to_vec()));
    }

    #[test]
    fn a_second_deletion_keeps_a_file_that_the_snapshot_ignores() {
        use merge_session::SaveError;
        use vcs::VcsError;
        let (fixture, _) = deleted_right();
        let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
        let mut opened = loaded.open(MergeOptions::default()).expect("it aligns");
        let deletion = taking(&mut opened, 1);
        deletion.save(&opened.destination, None).expect("saved");
        fixture.write(".gitignore", b"a.txt\n");
        fixture.write("a.txt", NEWER);
        let error = deletion.save(&opened.destination, None).expect_err("jj has not stored it");
        assert!(
            matches!(&error, SaveError::Delete { path, source: VcsError::UnstoredFile } if path == "a.txt"),
            "{error:?}"
        );
        assert_eq!(std::fs::read(fixture.root().join("a.txt")).expect("the file stays"), NEWER);
    }

    #[test]
    fn taking_the_deleted_side_removes_the_file_from_the_commit() {
        let (fixture, merge) = deleted_right();
        let mut opened =
            at_commit(&fixture, &merge.commit).open(MergeOptions::default()).expect("it aligns");
        let saved = taking(&mut opened, 1).save(&opened.destination, None);
        assert_eq!(saved.expect("saved"), RESOLVED);
        assert_eq!(fixture.held_in(&fixture.latest(&merge), "a.txt"), Held::Absent);
        assert!(!fixture.root().join("a.txt").exists());
        let saved = taking(&mut opened, 0).save(&opened.destination, None);
        assert_eq!(saved.expect("saved again"), RESOLVED);
        assert_eq!(fixture.held_in(&fixture.latest(&merge), "a.txt"), Held::File(LEFT.to_vec()));
    }

    #[test]
    fn a_side_deleted_against_an_empty_file_is_refused_in_a_commit() {
        let fixture = vcs_jj::testing::Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("a.txt", BASE)]);
        let left = fixture.commit_on(&[&base], "left", &[("a.txt", b"")]);
        let right = fixture.commit_on(&[&base], "right", &[]);
        let merge = fixture.commit_merged(&[&left, &right], "merge", &[]);
        let error = resolve::load_at_commit(
            fixture.root().as_std_path(),
            &merge.commit,
            Path::new("a.txt"),
            &Discovery::new(ConfigEnv::default()),
        )
        .expect_err("no text");
        assert!(
            matches!(&error, ResolveError::EmptyOrDeleted(path) if path == "a.txt"),
            "{error:?}"
        );
    }

    /// The automatic merge of `a.txt` in `merge` with every conflict taken from the left.
    fn left_picked(
        fixture: &vcs_jj::testing::Fixture,
        merge: &vcs_jj::testing::Committed,
    ) -> resolve::Opened {
        use merge_core::document::{Command, PickScope};
        use merge_core::merge3::Source;
        let mut opened = at_commit(fixture, &merge.commit)
            .open(merge_core::document::MergeOptions::default())
            .expect("labels fit");
        opened
            .doc
            .apply(Command::PickAll {
                scope: PickScope::Unresolved,
                sources: vec![Source::Side(0)],
            })
            .expect("left is an input");
        opened
    }

    /// A checkout that fails after the write leaves the commit rewritten and the working copy
    /// stale; the save says so. Unix only: a read-only directory blocks the checkout.
    #[cfg(unix)]
    #[test]
    fn a_save_into_a_commit_whose_checkout_fails_reports_the_stale_working_copy() {
        use merge_core::document::OutputEnding;
        use std::os::unix::fs::PermissionsExt as _;
        const READ_ONLY_DIR: u32 = 0o555;
        const WRITABLE_DIR: u32 = 0o755;
        let (fixture, merge) = stacked();
        let opened = left_picked(&fixture, &merge);
        let root = fixture.root().as_std_path().to_owned();
        let set_mode = |mode| {
            std::fs::set_permissions(&root, std::fs::Permissions::from_mode(mode)).expect("chmod");
        };
        set_mode(READ_ONLY_DIR);
        let saved = EncodedOutput::new(&opened.doc, OutputEnding::Keep)
            .unwrap()
            .save(&opened.destination, None);
        set_mode(WRITABLE_DIR);
        assert_eq!(
            saved.expect("written into the commit"),
            merge_session::Written {
                code: ExitCode::Resolved,
                recorded: Recorded::StaleWorkingCopy
            }
        );
        assert_eq!(
            fixture.held_in(&fixture.latest(&merge), "a.txt"),
            vcs_jj::testing::Held::File(LEFT.to_vec())
        );
    }

    /// A save previews, the user confirms, and a descendant lands before the write: the
    /// write is refused, so it never touches a commit the preview did not name.
    #[test]
    fn a_save_after_its_preview_is_refused_once_the_repository_moves() {
        use merge_session::SaveError;
        use merge_session::ending::After;
        use merge_session::session::{SaveTarget, Session};
        let (fixture, merge) = stacked();
        let opened = left_picked(&fixture, &merge);
        let target = SaveTarget { destination: Some(opened.destination), ..SaveTarget::default() };
        let mut session = Session::new(opened.doc, target, None);
        let mut job = session.start_save(After::Stay).expect("a save starts");
        let preview = job.preview().expect("a commit's save previews").expect("previewed");
        assert_eq!(effects(&preview), [(vec!["a.txt"], vec![]), (vec!["a.txt"], vec![])]);
        fixture.commit_merged(&[&merge], "late", &[("c.txt", b"c\n")]);
        let operations = fixture.operation_count();
        let saved = job.run();
        let Err(SaveError::Commit { path, source: VcsError::Backend { source, .. } }) =
            saved.outcome()
        else {
            panic!("expected a refusal of the commit, got {:?}", saved.outcome());
        };
        assert_eq!(path, "a.txt");
        assert!(
            matches!(
                source.downcast_ref::<vcs_jj::JjError>(),
                Some(vcs_jj::JjError::ChangedSincePreview(op))
                    if preview.operation.starts_with(op.as_str())
            ),
            "{source:?}"
        );
        assert_eq!(fixture.operation_count(), operations);
        assert_eq!(
            fixture.held_in(&fixture.latest(&merge), "a.txt"),
            vcs_jj::testing::Held::Conflict
        );
    }

    #[test]
    fn a_save_after_its_preview_is_written_while_the_repository_stays() {
        use merge_session::ending::After;
        use merge_session::session::{SaveTarget, Session};
        let (fixture, merge) = stacked();
        let opened = left_picked(&fixture, &merge);
        let target = SaveTarget { destination: Some(opened.destination), ..SaveTarget::default() };
        let mut session = Session::new(opened.doc, target, None);
        let mut job = session.start_save(After::Stay).expect("a save starts");
        job.preview().expect("a commit's save previews").expect("previewed");
        let saved = job.run();
        assert_eq!(
            saved.outcome().as_ref().expect("written"),
            &merge_session::Written { code: ExitCode::Resolved, recorded: Recorded::Held }
        );
        assert_eq!(
            fixture.held_in(&fixture.latest(&merge), "a.txt"),
            vcs_jj::testing::Held::File(LEFT.to_vec())
        );
    }

    #[test]
    fn a_save_the_commit_refuses_is_a_failed_write() {
        use merge_core::document::OutputEnding;
        use merge_session::SaveError;
        use merge_session::ending::Undone;
        let (fixture, merge) = stacked();
        let opened = at_commit(&fixture, &merge.commit)
            .open(merge_core::document::MergeOptions::default())
            .expect("labels fit");
        // Another run resolves the path in the commit first, so the conflict this run read
        // is gone.
        commit(&at_commit(&fixture, &merge.commit).destination)
            .write(RIGHT, WRITE)
            .expect("the other run's save is written");
        let error = EncodedOutput::new(&opened.doc, OutputEnding::Keep)
            .unwrap()
            .save(&opened.destination, None)
            .expect_err("the conflict changed");
        let SaveError::Commit { path, source: VcsError::Backend { source, .. } } = &error else {
            panic!("expected a refusal of the commit, got {error:?}");
        };
        assert_eq!(path, "a.txt");
        assert!(
            matches!(
                source.downcast_ref::<vcs_jj::JjError>(),
                Some(vcs_jj::JjError::ConflictChanged { path, .. }) if path == "a.txt"
            ),
            "{source:?}"
        );
        assert_eq!(Undone::of(&error), Undone::Write);
        assert_eq!(
            fixture.held_in(&fixture.latest(&merge), "a.txt"),
            vcs_jj::testing::Held::File(RIGHT.to_vec())
        );
    }

    #[test]
    fn a_second_save_after_one_that_kept_markers_is_written() {
        let (fixture, merge) = stacked();
        let (markers, commit) = markers_in(&fixture, &merge);
        let text = String::from_utf8(markers).expect("UTF-8");
        let edited = text.replacen("\nleft\n", "\nleft edited\n", 1);
        assert_ne!(edited, text, "the left side is in the markers");
        commit.write(edited.as_bytes(), WRITE).expect("the first save is written");
        assert_eq!(
            fixture.held_in(&fixture.latest(&merge), "a.txt"),
            vcs_jj::testing::Held::Conflict
        );
        // A clone shares the commit the save wrote, as a save job's copy of the destination
        // does.
        let copy = commit.clone();
        let preview = copy.write(RIGHT, DRY_RUN).expect("previewed after the save");
        assert!(preview.resolved, "{preview:?}");
        copy.write(RIGHT, WRITE).expect("the second save is written");
        assert_eq!(
            fixture.held_in(&fixture.latest(&merge), "a.txt"),
            vcs_jj::testing::Held::File(RIGHT.to_vec())
        );
    }

    #[test]
    fn the_working_copys_conflict_has_no_preview() {
        let fixture = jj_on_disk(LEFT, RIGHT);
        let loaded = load(fixture.root().as_std_path(), Path::new("a.txt")).expect("it loads");
        assert!(loaded.destination.in_commit().is_none(), "{:?}", loaded.destination);
    }
}
