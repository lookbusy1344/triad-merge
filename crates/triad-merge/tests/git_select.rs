//! `stage`, `unstage` and `discard` end to end, headless (spec §7.6): the index and the
//! working tree each leaves.

use std::process::{Command, Output};

use camino::Utf8Path;
use vcs::testing::Entry;
use vcs_git::testing::Fixture;

const BINARY: &str = env!("CARGO_BIN_EXE_triad-merge");
const RESOLVED: i32 = 0;
const ERROR: i32 = 3;
const OLD: &[u8] = b"a\nb\nc\nd\ne\n";
const NEW: &[u8] = b"a\nB\nc\nD\ne\n";
/// The file with only its first change, and with only its second.
const FIRST: &[u8] = b"a\nB\nc\nd\ne\n";
const SECOND: &[u8] = b"a\nb\nc\nD\ne\n";

static SCRATCH: std::sync::LazyLock<tempfile::TempDir> =
    std::sync::LazyLock::new(|| tempfile::tempdir().expect("a scratch directory"));

fn triad(dir: &Utf8Path, args: &[&str]) -> Output {
    command(dir).args(args).output().expect("binary runs")
}

fn command(dir: &Utf8Path) -> Command {
    let mut command = Command::new(BINARY);
    command
        .env("TRIAD_LOG_DIR", SCRATCH.path())
        .env("TRIAD_CONFIG", SCRATCH.path().join("no-config.triad"))
        .env("GIT_CONFIG_GLOBAL", SCRATCH.path().join("no-gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("JJ_CONFIG", SCRATCH.path().join("no-jjconfig.toml"))
        .env_remove("TRIAD_LOG")
        .current_dir(dir);
    command
}

fn outcome(output: &Output) -> (Option<i32>, String, String) {
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (output.status.code(), text(&output.stdout), text(&output.stderr))
}

fn quiet() -> (Option<i32>, String, String) {
    (Some(RESOLVED), String::new(), String::new())
}

/// Run `args` headless in the repository with `lines` as its command file, kept out of it.
fn run(fixture: &Fixture, args: &[&str], lines: &[&str]) -> Output {
    let commands = tempfile::NamedTempFile::new().expect("a command file");
    std::fs::write(commands.path(), lines.join("\n")).expect("written");
    let path = commands.path().to_str().expect("UTF-8");
    triad(fixture.root(), &[args, &["--headless", "--commands", path]].concat())
}

/// The line that drops the whole change of `path`.
fn drop_all(path: &str) -> String {
    format!(
        r#"{{"path":"{path}","command":{{"PickAll":{{"scope":"All","sources":[{{"Side":0}}]}}}}}}"#
    )
}

/// The line that drops region `ix` of `path`'s change.
fn drop_region(path: &str, ix: usize) -> String {
    format!(
        r#"{{"path":"{path}","command":{{"Pick":{{"region":{ix},"sources":[{{"Side":0}}]}}}}}}"#
    )
}

/// Every index entry: its path, whether it is executable, and its bytes.
fn index(fixture: &Fixture) -> Vec<(String, bool, Vec<u8>)> {
    let repo = gix::open(fixture.root()).expect("the repository opens");
    let index = repo.open_index().expect("the index is read");
    let held = |entry: &gix::index::Entry| {
        let blob = repo.find_object(entry.id).expect("the blob").detach().data;
        let executable = entry.mode == gix::index::entry::Mode::FILE_EXECUTABLE;
        (entry.path(&index).to_string(), executable, blob)
    };
    index.entries().iter().map(held).collect()
}

fn entry(path: &str, bytes: &[u8]) -> (String, bool, Vec<u8>) {
    (path.to_owned(), false, bytes.to_vec())
}

fn on_disk(fixture: &Fixture, path: &str) -> Option<Vec<u8>> {
    std::fs::read(fixture.root().join(path)).ok()
}

/// `a.txt` with two changes on disk, and `gone.txt` deleted there.
fn changed() -> Fixture {
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("a.txt", OLD), ("gone.txt", b"g\n")];
    fixture.commit("one", files);
    fixture.stage(files);
    fixture.write("a.txt", NEW);
    fixture
}

#[test]
fn stage_puts_the_changes_kept_into_the_index_and_leaves_the_files() {
    let fixture = changed();
    let ran = run(&fixture, &["stage"], &[&drop_region("a.txt", 3)]);
    assert_eq!(outcome(&ran), quiet());
    assert_eq!(index(&fixture), [entry("a.txt", FIRST)], "the deletion is staged whole");
    assert_eq!(on_disk(&fixture, "a.txt").as_deref(), Some(NEW));
    assert_eq!(on_disk(&fixture, "gone.txt"), None);
    let rest = run(&fixture, &["stage"], &[]);
    assert_eq!(outcome(&rest), quiet());
    assert_eq!(index(&fixture), [entry("a.txt", NEW)], "a second run goes on from the first");
}

#[test]
fn a_dropped_deletion_stays_unstaged() {
    let fixture = changed();
    let ran = run(&fixture, &["stage"], &[&drop_all("gone.txt")]);
    assert_eq!(outcome(&ran), quiet());
    assert_eq!(index(&fixture), [entry("a.txt", NEW), entry("gone.txt", b"g\n")]);
}

#[test]
fn unstage_keeps_in_the_index_what_is_kept() {
    let fixture = changed();
    fixture.stage(&[("a.txt", NEW), ("new.txt", b"n\n")]);
    let lines = [drop_region("a.txt", 1), drop_all("new.txt"), drop_all("gone.txt")];
    let ran = run(&fixture, &["unstage"], &lines.each_ref().map(String::as_str));
    assert_eq!(outcome(&ran), quiet());
    assert_eq!(index(&fixture), [entry("a.txt", SECOND), entry("gone.txt", b"g\n")]);
    assert_eq!(on_disk(&fixture, "a.txt").as_deref(), Some(NEW));
}

#[test]
fn discard_takes_the_changes_dropped_out_of_the_files() {
    let fixture = changed();
    let before = index(&fixture);
    let lines = [drop_region("a.txt", 1), drop_all("gone.txt")];
    let ran = run(&fixture, &["discard"], &lines.each_ref().map(String::as_str));
    assert_eq!(outcome(&ran), quiet());
    assert_eq!(on_disk(&fixture, "a.txt").as_deref(), Some(SECOND));
    assert_eq!(on_disk(&fixture, "gone.txt").as_deref(), Some(&b"g\n"[..]), "it comes back");
    assert_eq!(index(&fixture), before);
}

#[test]
fn discard_with_every_change_kept_touches_no_file() {
    let fixture = changed();
    let path = fixture.root().join("a.txt");
    let modified = || std::fs::metadata(&path).and_then(|m| m.modified()).expect("a time");
    let before = modified();
    assert_eq!(outcome(&run(&fixture, &["discard"], &[])), quiet());
    assert_eq!((modified(), on_disk(&fixture, "gone.txt")), (before, None));
}

#[test]
fn paths_are_relative_to_the_working_directory_and_take_untracked_files() {
    let fixture = changed();
    fixture.write("dir/n.txt", b"n\n");
    fixture.write("dir/m.txt", b"m\n");
    let dir = fixture.root().join("dir");
    let ran = triad(&dir, &["stage", "n.txt", "--headless"]);
    assert_eq!(outcome(&ran), quiet());
    let untouched = [entry("a.txt", OLD), entry("dir/n.txt", b"n\n"), entry("gone.txt", b"g\n")];
    assert_eq!(index(&fixture), untouched);
    let ran = triad(&dir, &["stage", "..", "--headless"]);
    assert_eq!(outcome(&ran), quiet());
    assert_eq!(
        index(&fixture),
        [entry("a.txt", NEW), entry("dir/m.txt", b"m\n"), entry("dir/n.txt", b"n\n")]
    );
}

#[test]
fn literal_git_pathspecs_keep_scoped_selection_in_its_paths() {
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("bad.txt", OLD), ("dir/ok.txt", OLD)];
    fixture.stage(files);
    fixture.write("bad.txt", NEW);
    fixture.write("dir/ok.txt", NEW);
    fixture.append_config("[filter \"broken\"]\n\tclean = false\n\trequired = true\n");
    fixture.write(".gitattributes", b"bad.txt filter=broken\n");
    let ran = command(&fixture.root().join("dir"))
        .env("GIT_LITERAL_PATHSPECS", "1")
        .args(["stage", "ok.txt", "--headless"])
        .output()
        .expect("binary runs");
    assert_eq!(outcome(&ran), quiet());
    assert_eq!(index(&fixture), [entry("bad.txt", OLD), entry("dir/ok.txt", NEW)]);
}

/// Two names that differ in case are two files, whatever git is told of pathspecs.
#[test]
fn git_icase_pathspecs_run_no_filter_of_a_file_named_in_another_case() {
    let fixture = Fixture::new();
    fixture.stage(&[("dir/ok.txt", OLD), ("DIR/OK.txt", OLD)]);
    fixture.write("dir/ok.txt", NEW);
    fixture.write("DIR/OK.txt", NEW);
    fixture.append_config(
        "[core]\n\tignorecase = false\n[filter \"broken\"]\n\tclean = false\n\trequired = true\n",
    );
    fixture.write(".gitattributes", b"DIR/OK.txt filter=broken\n");
    let ran = command(fixture.root())
        .env("GIT_ICASE_PATHSPECS", "1")
        .args(["stage", "dir/ok.txt", "--headless"])
        .output()
        .expect("binary runs");
    assert_eq!(outcome(&ran), quiet());
}

#[test]
fn a_path_outside_the_repository_is_refused() {
    let (fixture, other) = (changed(), tempfile::tempdir().expect("another directory"));
    let outside = dunce::canonicalize(other.path()).expect("canonical").join("x");
    let outside = outside.to_str().expect("UTF-8");
    let ran = triad(fixture.root(), &["stage", outside, "--headless"]);
    let expected = format!("triad-merge: {outside} is outside the repository\n");
    assert_eq!(outcome(&ran), (Some(ERROR), String::new(), expected));
}

#[test]
fn nothing_to_choose_ends_without_a_window() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", OLD)]);
    fixture.stage(&[("a.txt", OLD)]);
    fixture.write("a.txt", OLD);
    for command in ["stage", "unstage", "discard"] {
        let expected = (Some(RESOLVED), format!("no changes to {command}\n"), String::new());
        assert_eq!(outcome(&triad(fixture.root(), &[command])), expected);
    }
}

#[test]
fn a_conflicted_path_is_left_out_by_name() {
    let fixture = changed();
    let sides = [OLD, b"l\n", b"r\n"].map(|bytes| Some(Entry::File(bytes)));
    fixture.stage_conflicts(&[("a.txt", OLD)], &[("c.txt", sides)]);
    fixture.write("c.txt", b"<<<<<<<\n");
    let ran = run(&fixture, &["stage"], &[]);
    let said = "c.txt is left out: it has a conflict; triad-merge resolve takes it\n";
    assert_eq!(outcome(&ran), (Some(RESOLVED), said.to_owned(), String::new()));
    let stages: Vec<_> = index(&fixture).into_iter().map(|(path, ..)| path).collect();
    assert_eq!(stages, ["a.txt", "c.txt", "c.txt", "c.txt"]);
    assert_eq!(index(&fixture)[0], entry("a.txt", NEW));
}

#[test]
fn unstage_names_a_conflicted_path_beside_the_staged_ones() {
    let fixture = changed();
    let sides = [OLD, b"l\n", b"r\n"].map(|bytes| Some(Entry::File(bytes)));
    fixture.stage_conflicts(&[("a.txt", NEW), ("gone.txt", b"g\n")], &[("c.txt", sides)]);
    let said = "c.txt is left out: it has a conflict; triad-merge resolve takes it\n";
    let ran = run(&fixture, &["unstage"], &[&drop_all("a.txt")]);
    assert_eq!(outcome(&ran), (Some(RESOLVED), said.to_owned(), String::new()));
    let paths: Vec<_> = index(&fixture).into_iter().map(|(path, ..)| path).collect();
    assert_eq!(paths, ["a.txt", "c.txt", "c.txt", "c.txt", "gone.txt"]);
    assert_eq!(index(&fixture)[0], entry("a.txt", OLD));
    let ran = run(&fixture, &["unstage", "a.txt"], &[]);
    let nothing = "no changes to unstage\n";
    assert_eq!(outcome(&ran), (Some(RESOLVED), nothing.to_owned(), String::new()), "not asked for");
}

#[test]
fn outside_every_repository_it_is_an_error() {
    let dir = tempfile::tempdir().expect("a directory");
    let root = dunce::canonicalize(dir.path()).expect("canonical");
    let root = Utf8Path::from_path(&root).expect("UTF-8");
    let expected = format!("triad-merge: {root} is not inside a git or jj repository\n");
    let ran = triad(root, &["stage"]);
    assert_eq!(outcome(&ran), (Some(ERROR), String::new(), expected));
}

#[cfg(unix)]
#[test]
fn a_mode_change_is_staged_and_discarded_with_its_file() {
    use std::os::unix::fs::PermissionsExt as _;
    let fixture = changed();
    let file = fixture.root().join("a.txt");
    let executable = || {
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("set");
    };
    executable();
    assert_eq!(outcome(&run(&fixture, &["stage"], &[])), quiet());
    assert_eq!(index(&fixture), [("a.txt".to_owned(), true, NEW.to_vec())]);

    let fixture = changed();
    let file = fixture.root().join("a.txt");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("set");
    assert_eq!(outcome(&run(&fixture, &["discard"], &[&drop_all("a.txt")])), quiet());
    let mode = std::fs::metadata(&file).expect("there").permissions().mode();
    assert_eq!(mode & 0o111, 0);
    assert_eq!(on_disk(&fixture, "a.txt").as_deref(), Some(OLD));
}

/// What lies behind a link is none of the repository's, whatever its size.
#[cfg(unix)]
#[test]
fn a_directory_replaced_by_a_link_to_a_large_file_is_staged() {
    /// `max-file-size-mib` is 256 without a setting.
    const PAST_DEFAULT_LIMIT: u64 = (256 << 20) + 1;
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("a/b", OLD)];
    fixture.commit("one", files);
    fixture.stage(files);
    let outside = tempfile::tempdir().expect("another directory");
    let large = std::fs::File::create(outside.path().join("b")).expect("made");
    large.set_len(PAST_DEFAULT_LIMIT).expect("a sparse file");
    let target = outside.path().to_str().expect("UTF-8");
    std::os::unix::fs::symlink(target, fixture.root().join("a")).expect("linked");
    assert_eq!(outcome(&run(&fixture, &["stage", "a"], &[])), quiet());
    assert_eq!(index(&fixture), [entry("a", target.as_bytes())]);
}

/// The index alone says that a path is in conflict, so its file is not needed.
#[cfg(unix)]
#[test]
fn an_unreadable_conflict_is_left_out_and_the_rest_staged() {
    use std::os::unix::fs::PermissionsExt as _;
    let fixture = changed();
    let sides = [OLD, b"l\n", b"r\n"].map(|bytes| Some(Entry::File(bytes)));
    fixture.stage_conflicts(&[("a.txt", OLD)], &[("c.txt", sides)]);
    let file = fixture.write("c.txt", b"<<<<<<<\n");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).expect("set");
    let said = "c.txt is left out: it has a conflict; triad-merge resolve takes it\n";
    let ran = run(&fixture, &["stage"], &[]);
    assert_eq!(outcome(&ran), (Some(RESOLVED), said.to_owned(), String::new()));
    assert_eq!(index(&fixture)[0], entry("a.txt", NEW));
}

/// Opening a named pipe waits for a writer that never comes, so a path that holds one is left
/// out unopened. `git add` refuses it.
#[cfg(unix)]
#[test]
fn a_named_pipe_is_left_out_and_the_rest_chosen_from() {
    let pipe = |fixture: &Fixture, path: &str| {
        let made = Command::new("mkfifo").arg(fixture.root().join(path)).status().expect("runs");
        assert!(made.success());
    };
    let fixture = changed();
    pipe(&fixture, "gone.txt");
    let said = "gone.txt is left out: it is no regular file\n";
    let drop_a = drop_all("a.txt");
    let ran = run(&fixture, &["stage"], &[]);
    assert_eq!(outcome(&ran), (Some(RESOLVED), said.to_owned(), String::new()));
    assert_eq!(index(&fixture), [entry("a.txt", NEW), entry("gone.txt", b"g\n")]);
    fixture.write("a.txt", OLD);
    let ran = run(&fixture, &["discard"], &[&drop_a]);
    assert_eq!(outcome(&ran), (Some(RESOLVED), said.to_owned(), String::new()));
    assert_eq!(on_disk(&fixture, "a.txt").as_deref(), Some(NEW));

    let fixture = changed();
    let sides = [OLD, b"l\n", b"r\n"].map(|bytes| Some(Entry::File(bytes)));
    fixture.stage_conflicts(&[("a.txt", OLD)], &[("c.txt", sides)]);
    pipe(&fixture, "c.txt");
    let said = "c.txt is left out: it has a conflict; triad-merge resolve takes it\n";
    let ran = run(&fixture, &["stage"], &[]);
    assert_eq!(outcome(&ran), (Some(RESOLVED), said.to_owned(), String::new()));
    assert_eq!(index(&fixture)[0], entry("a.txt", NEW));
}

#[cfg(unix)]
#[test]
fn discard_replaces_a_link_only_when_its_change_is_dropped() {
    use std::os::unix::fs::{MetadataExt as _, symlink};
    let fixture = Fixture::new();
    let entries = [("link", Entry::Symlink("old"))];
    fixture.commit_entries("one", &entries);
    fixture.stage_entries(&entries);
    let link = fixture.root().join("link");
    symlink("new", &link).expect("linked");
    let held = || {
        let inode = std::fs::symlink_metadata(&link).expect("there").ino();
        (inode, std::fs::read_link(&link).expect("a link"))
    };
    let before = held();
    assert_eq!(outcome(&run(&fixture, &["discard"], &[])), quiet());
    assert_eq!(held(), before, "the same link, not a new one");
    let drop_file = r#"{"path":"link","command":{"PickFile":{"source":{"Side":0}}}}"#;
    assert_eq!(outcome(&run(&fixture, &["discard"], &[drop_file])), quiet());
    assert_eq!(held().1, std::path::Path::new("old"));
}

/// git reads the owner's bit alone; jj reads everyone's.
#[cfg(unix)]
#[test]
fn a_file_only_its_group_may_execute_is_plain_to_git() {
    use std::os::unix::fs::PermissionsExt as _;
    const GROUP_EXECUTES: u32 = 0o654;
    const PERMISSIONS: u32 = 0o777;
    let fixture = changed();
    let file = fixture.root().join("a.txt");
    let mode = || {
        let metadata = std::fs::metadata(&file).expect("there");
        metadata.permissions().mode() & PERMISSIONS
    };
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(GROUP_EXECUTES)).expect("set");
    assert_eq!(outcome(&run(&fixture, &["discard"], &[])), quiet());
    assert_eq!(mode(), GROUP_EXECUTES, "a file kept is not written");
    assert_eq!(outcome(&run(&fixture, &["discard"], &[&drop_region("a.txt", 1)])), quiet());
    assert_eq!(on_disk(&fixture, "a.txt").as_deref(), Some(SECOND));
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(GROUP_EXECUTES)).expect("set");
    assert_eq!(outcome(&run(&fixture, &["stage"], &[])), quiet());
    assert_eq!(index(&fixture), [entry("a.txt", SECOND)]);
}

/// Windows files hold no executable bit, so the bit is git's, not that of a file on disk.
#[test]
fn a_staged_mode_change_is_unstaged_with_and_without_a_change_of_text() {
    let drop_file = r#"{"path":"a.txt","command":{"PickFile":{"source":{"Side":0}}}}"#;
    let executable = |bytes: &[u8]| ("a.txt".to_owned(), true, bytes.to_vec());
    for (staged, dropped, left) in [
        (OLD, drop_file.to_owned(), entry("a.txt", OLD)),
        (NEW, drop_file.to_owned(), entry("a.txt", NEW)),
        (NEW, drop_region("a.txt", 1), executable(SECOND)),
    ] {
        let fixture = Fixture::new();
        fixture.commit("one", &[("a.txt", OLD)]);
        fixture.stage_entries(&[("a.txt", Entry::Executable(staged))]);
        assert_eq!(outcome(&run(&fixture, &["unstage"], &[])), quiet());
        assert_eq!(index(&fixture), [executable(staged)]);
        assert_eq!(outcome(&run(&fixture, &["unstage"], &[&dropped])), quiet());
        assert_eq!(index(&fixture), [left]);
    }
}

/// As git takes it: a link is the path named, not the file it leads to.
#[cfg(unix)]
#[test]
fn a_link_named_is_staged_itself() {
    let fixture = changed();
    std::os::unix::fs::symlink("a.txt", fixture.root().join("link")).expect("linked");
    let ran = triad(fixture.root(), &["stage", "link", "--headless"]);
    assert_eq!(outcome(&ran), quiet());
    let expected = [entry("a.txt", OLD), entry("gone.txt", b"g\n"), entry("link", b"a.txt")];
    assert_eq!(index(&fixture), expected);
}

/// As `git add a/b` does, when the directory `a` replaced a tracked file.
#[test]
fn a_file_staged_below_a_tracked_file_replaces_it() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a", OLD)]);
    fixture.stage(&[("a", OLD)]);
    fixture.write("a/b", NEW);
    assert_eq!(outcome(&run(&fixture, &["stage", "a/b"], &[])), quiet());
    assert_eq!(index(&fixture), [entry("a/b", NEW)]);
}

#[test]
fn unstaging_a_deletion_below_a_staged_file_alone_is_refused() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a/b", OLD)]);
    fixture.stage(&[("a", NEW)]);
    let ran = run(&fixture, &["unstage", "a/b"], &[&drop_all("a/b")]);
    let said = "triad-merge: cannot keep both a and a/b: a would be a file and a directory\n";
    assert_eq!(outcome(&ran), (Some(ERROR), String::new(), said.to_owned()));
    assert_eq!(index(&fixture), [entry("a", NEW)]);
    let ran = run(&fixture, &["unstage", "a/b"], &[&drop_all("a/b"), &drop_all("a")]);
    assert_eq!(outcome(&ran), quiet());
    assert_eq!(index(&fixture), [entry("a/b", OLD)]);
}

/// The file that comes back lies behind a link now. Refused, the save leaves what the link
/// leads to alone.
#[cfg(unix)]
#[test]
fn a_restore_behind_a_link_leaves_the_links_target() {
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("src/a", OLD)];
    fixture.commit("one", files);
    fixture.stage(files);
    let outside = tempfile::tempdir().expect("another directory");
    std::fs::create_dir(outside.path().join("a")).expect("made");
    std::os::unix::fs::symlink(outside.path(), fixture.root().join("src")).expect("linked");
    let ran = run(&fixture, &["discard"], &[&drop_all("src/a")]);
    let root = fixture.root().canonicalize_utf8().expect("canonical");
    let expected = format!("triad-merge: cannot write {root}/src/a: {root}/src is a link\n");
    assert_eq!(outcome(&ran), (Some(ERROR), String::new(), expected));
    assert!(outside.path().join("a").is_dir());
}

mod jj_repo {
    use super::*;

    #[test]
    fn a_jj_repository_names_the_jj_command() {
        let fixture = vcs_jj::testing::Fixture::new();
        let cases = [
            ("stage", "jj split --tool triad"),
            ("unstage", "jj squash -i --tool triad"),
            ("discard", "jj restore -i --tool triad"),
        ];
        for (command, instead) in cases {
            let expected = format!(
                "triad-merge: {command} needs a git repository; in a jj repository, use {instead}\n"
            );
            let ran = triad(fixture.root(), &[command]);
            assert_eq!(outcome(&ran), (Some(ERROR), String::new(), expected));
        }
    }
}

/// `git add` refuses such a path too: the file belongs to another path, or to no path of the
/// repository.
#[cfg(unix)]
#[test]
fn a_path_behind_a_link_is_refused() {
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("real/a", OLD)];
    fixture.commit("one", files);
    fixture.stage(files);
    fixture.write("real/a", NEW);
    std::os::unix::fs::symlink("real", fixture.root().join("alias")).expect("linked");
    std::os::unix::fs::symlink(".", fixture.root().join("here")).expect("linked");
    let root = dunce::canonicalize(fixture.root()).expect("canonical");
    for (link, below) in [("alias", "a"), ("here", "real")] {
        let link = root.join(link);
        let expected = format!(
            "triad-merge: {} is behind the symbolic link {}\n",
            link.join(below).display(),
            link.display()
        );
        for command in ["stage", "discard"] {
            let path = link.join(below);
            let ran =
                triad(fixture.root(), &[command, path.to_str().expect("UTF-8"), "--headless"]);
            assert_eq!(outcome(&ran), (Some(ERROR), String::new(), expected.clone()), "{command}");
        }
    }
    let ran = triad(fixture.root(), &["stage", "alias/a", "--headless"]);
    assert_eq!(ran.status.code(), Some(ERROR), "relative to the working directory too");
    assert_eq!(index(&fixture), [entry("real/a", OLD)]);
    assert_eq!(outcome(&triad(fixture.root(), &["stage", "alias", "--headless"])), quiet());
    assert_eq!(index(&fixture), [entry("alias", b"real"), entry("real/a", OLD)]);
}

/// The index and `HEAD` hold the path, whatever the working tree has in its place.
#[cfg(unix)]
#[test]
fn unstage_takes_a_path_whose_directory_a_link_replaced() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("dir/a", OLD)]);
    fixture.stage(&[("dir/a", NEW)]);
    fixture.write("real/a", NEW);
    std::os::unix::fs::symlink("real", fixture.root().join("dir")).expect("linked");
    assert_eq!(outcome(&run(&fixture, &["unstage", "dir/a"], &[&drop_all("dir/a")])), quiet());
    assert_eq!(index(&fixture), [entry("dir/a", OLD)]);
}

/// A link outside the repository that leads to its root names the root.
#[cfg(unix)]
#[test]
fn a_path_through_a_link_to_the_repository_is_inside_it() {
    let fixture = changed();
    let other = tempfile::tempdir().expect("another directory");
    let link = other.path().join("link");
    std::os::unix::fs::symlink(fixture.root(), &link).expect("linked");
    let path = link.join("a.txt");
    let ran = triad(fixture.root(), &["stage", path.to_str().expect("UTF-8"), "--headless"]);
    assert_eq!(outcome(&ran), quiet());
    assert_eq!(index(&fixture), [entry("a.txt", NEW), entry("gone.txt", b"g\n")]);
}

/// `--inspect` numbers the changes for `--commands`, and `--listed-at` holds the commands to
/// the changes that it printed (spec §7.6).
mod proposal {
    use serde_json::{Value, json};

    use super::*;

    const DIFFERENT: i32 = 1;

    fn inspected(fixture: &Fixture, args: &[&str]) -> (Option<i32>, Value) {
        let ran = triad(fixture.root(), &[args, &["--inspect", "--json"]].concat());
        assert!(ran.stderr.is_empty(), "{ran:?}");
        (ran.status.code(), serde_json::from_slice(&ran.stdout).expect("one JSON object"))
    }

    fn token(fixture: &Fixture, args: &[&str]) -> String {
        inspected(fixture, args).1["listing"].as_str().expect("a token").to_owned()
    }

    fn refused(command: &str, token: &str) -> (Option<i32>, String, String) {
        let said = format!(
            "triad-merge: the changes differ from listing {token}; \
             run {command} --inspect again with the same paths\n"
        );
        (Some(ERROR), String::new(), said)
    }

    #[test]
    fn inspect_prints_the_regions_of_each_changed_path() {
        let fixture = changed();
        let (code, report) = inspected(&fixture, &["stage"]);
        assert_eq!(code, Some(DIFFERENT));
        let token = report["listing"].as_str().expect("a token");
        assert!(token.len() == 16 && token.bytes().all(|b| b.is_ascii_hexdigit()), "{token}");
        assert_eq!(
            report,
            json!({
                "schema": 1,
                "command": "stage",
                "listing": token,
                "changes": 2,
                "files": [
                    { "path": "a.txt", "change": "modified", "file": "none", "regions": [
                        { "kind": "unchanged", "left": [0, 1], "right": [0, 1] },
                        { "kind": "changed", "left": [1, 2], "right": [1, 2] },
                        { "kind": "unchanged", "left": [2, 3], "right": [2, 3] },
                        { "kind": "changed", "left": [3, 4], "right": [3, 4] },
                        { "kind": "unchanged", "left": [4, 5], "right": [4, 5] },
                    ]},
                    { "path": "gone.txt", "change": "deleted", "file": "none", "regions": [
                        { "kind": "changed", "left": [0, 1], "right": [0, 0] },
                    ]},
                ],
                "skipped": [],
            })
        );
        assert_eq!(index(&fixture), [entry("a.txt", OLD), entry("gone.txt", b"g\n")]);
    }

    #[test]
    fn inspect_prints_text_without_json() {
        let fixture = changed();
        let token = token(&fixture, &["stage", "gone.txt"]);
        let ran = triad(fixture.root(), &["stage", "gone.txt", "--inspect"]);
        let said = format!(
            "at listing {token}\ndeleted gone.txt\n  changed left 0..1 right 0..0\nfiles: 1\n"
        );
        assert_eq!(outcome(&ran), (Some(DIFFERENT), said, String::new()));
    }

    /// A file whose executable bit alone changes has no lines to choose, as a binary file.
    #[cfg(unix)]
    #[test]
    fn inspect_prints_the_change_of_the_file_itself_as_text() {
        use std::os::unix::fs::PermissionsExt as _;
        let fixture = Fixture::new();
        let files: &[(&str, &[u8])] = &[("bit.sh", b"r\n"), ("c.bin", b"1\0"), ("run.sh", b"r\n")];
        fixture.commit("one", files);
        fixture.stage(files);
        fixture.write("c.bin", b"2\0\0");
        for (path, text) in [("bit.sh", b"r\n"), ("run.sh", b"s\n")] {
            let script = fixture.write(path, text);
            std::fs::set_permissions(script, std::fs::Permissions::from_mode(0o755)).expect("set");
        }
        let token = token(&fixture, &["stage"]);
        let said = format!(
            "at listing {token}\nmodified bit.sh\n  file whole left text right text executable\n\
             modified c.bin\n  file whole left binary right binary\n\
             modified run.sh\n  file executable\n  changed left 0..1 right 0..1\nfiles: 3\n"
        );
        let ran = triad(fixture.root(), &["stage", "--inspect"]);
        assert_eq!(outcome(&ran), (Some(DIFFERENT), said, String::new()));
    }

    #[test]
    fn inspect_tells_what_has_no_lines_and_what_is_left_out() {
        let fixture = Fixture::new();
        let files: &[(&str, &[u8])] = &[("c.bin", b"1\0")];
        fixture.commit("one", files);
        let sides = [OLD, b"l\n", b"r\n"].map(|bytes| Some(Entry::File(bytes)));
        fixture.stage_conflicts(files, &[("x.txt", sides)]);
        fixture.write("c.bin", b"2\0\0");
        fixture.write("x.txt", b"<<<<<<<\n");
        let (code, report) = inspected(&fixture, &["stage"]);
        assert_eq!(code, Some(DIFFERENT));
        assert_eq!(
            report["files"],
            json!([{ "path": "c.bin", "change": "modified", "file": "whole", "regions": [],
                "left": { "kind": "binary", "executable": false },
                "right": { "kind": "binary", "executable": false } }])
        );
        assert_eq!(
            report["skipped"],
            json!([{
                "path": "x.txt",
                "reason": "it has a conflict; triad-merge resolve takes it",
            }])
        );
    }

    #[test]
    fn inspect_of_no_change_lists_no_file() {
        let fixture = changed();
        let (code, report) = inspected(&fixture, &["unstage"]);
        assert_eq!(code, Some(RESOLVED));
        assert_eq!((&report["changes"], &report["files"]), (&json!(0), &json!([])));
    }

    #[test]
    fn a_listed_selection_is_written() {
        let fixture = changed();
        let token = token(&fixture, &["stage", "a.txt"]);
        let args = ["stage", "a.txt", "--listed-at", &token];
        assert_eq!(outcome(&run(&fixture, &args, &[&drop_region("a.txt", 1)])), quiet());
        assert_eq!(index(&fixture), [entry("a.txt", SECOND), entry("gone.txt", b"g\n")]);
    }

    /// The edit puts a line above the changes, so region 1 is another change.
    #[test]
    fn a_selection_of_changes_that_moved_on_writes_nothing() {
        let fixture = changed();
        let edited: &[u8] = b"0\na\nB\nc\nD\ne\n";
        let token = token(&fixture, &["discard"]);
        fixture.write("a.txt", edited);
        let args = ["discard", "--listed-at", &token];
        let ran = run(&fixture, &args, &[&drop_region("a.txt", 1)]);
        assert_eq!(outcome(&ran), refused("discard", &token));
        assert_eq!(on_disk(&fixture, "a.txt").as_deref(), Some(edited));
    }

    /// `stage` and `discard` list the same changes here, but a dropped change is lost in one.
    #[test]
    fn a_listing_is_for_its_command_and_its_paths() {
        let fixture = changed();
        let staged = token(&fixture, &["stage"]);
        let drop = drop_region("a.txt", 1);
        for args in [&["discard"][..], &["discard", "a.txt"], &["stage", "a.txt"]] {
            let args = [args, &["--listed-at", &staged]].concat();
            assert_eq!(outcome(&run(&fixture, &args, &[&drop])), refused(args[0], &staged));
        }
        assert_eq!(on_disk(&fixture, "a.txt").as_deref(), Some(NEW));
        assert_eq!(index(&fixture), [entry("a.txt", OLD), entry("gone.txt", b"g\n")]);
    }

    /// Nothing is left to choose, but the proposal was for changes that existed.
    #[test]
    fn a_listing_of_changes_that_are_gone_is_refused() {
        let fixture = changed();
        let token = token(&fixture, &["stage", "a.txt"]);
        fixture.write("a.txt", OLD);
        let args = ["stage", "a.txt", "--listed-at", &token];
        let ran = run(&fixture, &args, &[&drop_region("a.txt", 1)]);
        assert_eq!(outcome(&ran), refused("stage", &token));
    }

    /// Each refusal comes before a window opens: a window would not exit.
    #[test]
    fn a_window_is_refused_a_proposal_that_does_not_apply() {
        let fixture = changed();
        let commands = tempfile::NamedTempFile::new().expect("a command file");
        let path = commands.path().to_str().expect("UTF-8");
        std::fs::write(commands.path(), drop_region("b.txt", 1)).expect("written");
        let ran = triad(fixture.root(), &["stage", "--commands", path]);
        let said = "triad-merge: stage --commands in the window needs --listed-at TOKEN, \
                    the listing that stage --inspect printed\n";
        assert_eq!(outcome(&ran), (Some(ERROR), String::new(), said.to_owned()));
        let token = token(&fixture, &["stage"]);
        let ran = triad(fixture.root(), &["stage", "--commands", path, "--listed-at", &token]);
        let said = format!("triad-merge: {path}: line 1 names a path without a change: b.txt\n");
        assert_eq!(outcome(&ran), (Some(ERROR), String::new(), said));
        let stale = "0123456789abcdef";
        let ran = triad(fixture.root(), &["stage", "--commands", path, "--listed-at", stale]);
        assert_eq!(outcome(&ran), refused("stage", stale));
    }
}
