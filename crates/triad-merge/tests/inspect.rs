//! `triad-merge inspect` and `diff --inspect` through the binary: stdout, exit codes, errors.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BINARY: &str = env!("CARGO_BIN_EXE_triad-merge");

/// The binary, logging into a directory that outlives the process but not the test run, and
/// reading a settings file that does not exist, so tests leave the user's directories alone.
fn command() -> Command {
    static LOGS: std::sync::LazyLock<tempfile::TempDir> =
        std::sync::LazyLock::new(|| tempfile::tempdir().expect("log dir"));
    let mut command = Command::new(BINARY);
    command
        .env("TRIAD_LOG_DIR", LOGS.path())
        .env("TRIAD_CONFIG", LOGS.path().join("no-config.triad"))
        .env_remove("TRIAD_LOG");
    command
}
const ERROR_EXIT: i32 = 3;

#[cfg(unix)]
#[test]
fn process_substitution_inputs_keep_their_exact_diff_output() {
    let dir = tempfile::tempdir().expect("test files");
    let result = Command::new("bash")
        .args(["-c", "\"$1\" diff --inspect <(printf 'a\\n') <(printf 'b\\n')", "triad-test"])
        .arg(BINARY)
        .env("TRIAD_LOG_DIR", dir.path())
        .env("TRIAD_CONFIG", dir.path().join("no-config"))
        .env_remove("TRIAD_LOG")
        .output()
        .expect("process substitution runs");
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(result.stdout, b"changed left 0..1 right 0..1\nchanges: 1\n");
    assert_eq!(result.stderr, b"");
}

fn fixture(case: &str, file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/core").join(case).join(file)
}

fn triad(args: &[&std::ffi::OsStr]) -> Output {
    command().args(args).output().expect("binary runs")
}

fn merge_args<'a>(sub: &'a str, case: &str, extra: &'a [&'a str]) -> Vec<std::ffi::OsString> {
    std::iter::once(sub.into())
        .chain(["base", "left", "right"].map(|f| fixture(case, f).into_os_string()))
        .chain(extra.iter().map(Into::into))
        .collect()
}

fn run(args: &[std::ffi::OsString]) -> Output {
    triad(&args.iter().map(std::ffi::OsString::as_os_str).collect::<Vec<_>>())
}

#[test]
fn inspect_json_prints_the_schema_and_exits_1_on_conflicts() {
    let result = run(&merge_args("inspect", "conflict-bare-markers", &["--json"]));
    assert_eq!(String::from_utf8_lossy(&result.stderr), "");
    assert_eq!(result.status.code(), Some(1));
    let value: serde_json::Value = serde_json::from_slice(&result.stdout).expect("stdout is JSON");
    assert_eq!(value["schema"], 1);
    assert_eq!(value["conflicts"], 1);
    assert_eq!(value["regions"][1]["kind"], "conflict");
}

#[test]
fn inspect_exits_0_without_conflicts_and_writes_no_file() {
    let result = run(&merge_args("inspect", "clean-merge", &[]));
    assert_eq!(result.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&result.stdout),
        "left-only base 0..1 left 0..1 right 0..1\n\
         unchanged base 1..2 left 1..2 right 1..2\n\
         right-only base 2..3 left 2..3 right 2..3\n\
         conflicts: 0\n"
    );
}

#[test]
fn diff_inspect_follows_diff_exit_codes() {
    let base = fixture("clean-merge", "base");
    let left = fixture("clean-merge", "left");
    let differ =
        triad(&["diff".as_ref(), "--inspect".as_ref(), base.as_os_str(), left.as_os_str()]);
    assert_eq!(differ.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&differ.stdout),
        "changed left 0..1 right 0..1\nunchanged left 1..3 right 1..3\nchanges: 1\n"
    );
    let same = triad(&["diff".as_ref(), "--inspect".as_ref(), base.as_os_str(), base.as_os_str()]);
    assert_eq!(same.status.code(), Some(0));
}

#[test]
fn inspect_errors_exit_3() {
    let missing = fixture("clean-merge", "missing");
    let result =
        triad(&["inspect".as_ref(), missing.as_os_str(), missing.as_os_str(), missing.as_os_str()]);
    assert_eq!(result.status.code(), Some(ERROR_EXIT));
    assert_eq!(result.stdout, b"");
    let stderr = String::from_utf8_lossy(&result.stderr).into_owned();
    assert!(
        stderr.starts_with(&format!("triad-merge: cannot read {}: ", missing.display())),
        "{stderr}"
    );
}

/// `inspect` on the case that conflicts unless trailing whitespace is ignored, with a
/// settings file holding `settings`.
fn inspect_with_settings(settings: &str, extra: &[&str]) -> Output {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.triad");
    std::fs::write(&path, settings).expect("written");
    command()
        .env("TRIAD_CONFIG", &path)
        .args(merge_args("inspect", "whitespace-trailing-avoids-conflict", extra))
        .output()
        .expect("binary runs")
}

const CONFLICTS_EXIT: i32 = 1;

#[test]
fn the_settings_file_sets_the_whitespace_mode() {
    let none = inspect_with_settings("", &[]);
    assert_eq!(none.status.code(), Some(CONFLICTS_EXIT), "no setting: conflicts");
    let trailing = inspect_with_settings("ignore-whitespace = trailing\n", &[]);
    assert_eq!(trailing.status.code(), Some(0), "the setting avoids the conflict");
    assert!(trailing.stderr.is_empty(), "{}", String::from_utf8_lossy(&trailing.stderr));
}

#[test]
fn a_flag_overrides_the_settings_file() {
    let output =
        inspect_with_settings("ignore-whitespace = trailing\n", &["--ignore-whitespace", "none"]);
    assert_eq!(output.status.code(), Some(CONFLICTS_EXIT));
}

#[test]
fn a_bad_line_warns_and_the_other_lines_apply() {
    let output = inspect_with_settings("ignore-whitespace = trailing\ntab-width = 0\n", &[]);
    assert_eq!(output.status.code(), Some(0), "the whitespace line applies");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.starts_with("triad-merge: ")
            && stderr.ends_with("config.triad:2: tab-width 0 is outside 1–16\n")
            && stderr.lines().count() == 1,
        "{stderr}"
    );
}

#[test]
fn diff_inspect_ignores_line_endings_unless_the_setting_is_off() {
    let dir = tempfile::tempdir().expect("tempdir");
    let crlf = dir.path().join("crlf.txt");
    let lf = dir.path().join("lf.txt");
    std::fs::write(&crlf, "a\r\nb\r\nc\r\n").expect("written");
    std::fs::write(&lf, "a\nB\nc\n").expect("written");
    let compare = dir.path().join("config.triad");
    std::fs::write(&compare, "diff-ignore-line-endings = false\n").expect("written");
    let diff = |config: Option<&std::path::Path>| {
        let mut command = command();
        if let Some(config) = config {
            command.env("TRIAD_CONFIG", config);
        }
        command
            .arg("diff")
            .args(["--inspect".as_ref(), crlf.as_os_str(), lf.as_os_str()])
            .output()
            .expect("binary runs")
    };
    let ignored = diff(None);
    assert_eq!(
        String::from_utf8_lossy(&ignored.stdout),
        "unchanged left 0..1 right 0..1\n\
         changed left 1..2 right 1..2\n\
         unchanged left 2..3 right 2..3\n\
         changes: 1\n"
    );
    let compared = diff(Some(&compare));
    assert_eq!(
        String::from_utf8_lossy(&compared.stdout),
        "changed left 0..3 right 0..3\nchanges: 1\n"
    );
    std::fs::write(&lf, "a\nb\nc\n").expect("written");
    assert_eq!(diff(None).status.code(), Some(0), "equal but for line endings");
    assert_eq!(diff(Some(&compare)).status.code(), Some(1));
}

#[test]
fn diff_inspect_compares_case_unless_ignore_case_is_on() {
    let dir = tempfile::tempdir().expect("tempdir");
    let left = dir.path().join("left.txt");
    let right = dir.path().join("right.txt");
    std::fs::write(&left, "a\nB\nc\n").expect("written");
    std::fs::write(&right, "A\nb\nd\n").expect("written");
    let ignore = dir.path().join("config.triad");
    std::fs::write(&ignore, "ignore-case = true\n").expect("written");
    let diff = |config: Option<&std::path::Path>| {
        let mut command = command();
        if let Some(config) = config {
            command.env("TRIAD_CONFIG", config);
        }
        command
            .arg("diff")
            .args(["--inspect".as_ref(), left.as_os_str(), right.as_os_str()])
            .output()
            .expect("binary runs")
    };
    assert_eq!(
        String::from_utf8_lossy(&diff(None).stdout),
        "changed left 0..3 right 0..3\nchanges: 1\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&diff(Some(&ignore)).stdout),
        "unchanged left 0..2 right 0..2\n\
         changed left 2..3 right 2..3\n\
         changes: 1\n"
    );
    std::fs::write(&right, "A\nb\nC\n").expect("written");
    assert_eq!(diff(Some(&ignore)).status.code(), Some(0), "equal but for case");
    assert_eq!(diff(None).status.code(), Some(1));
}

#[test]
fn diff_inspect_counts_blank_line_changes_unless_diff_ignore_blank_lines_is_on() {
    let dir = tempfile::tempdir().expect("tempdir");
    let left = dir.path().join("left.txt");
    let right = dir.path().join("right.txt");
    std::fs::write(&left, "a\n\nb\n").expect("written");
    std::fs::write(&right, "a\nb\n  \n").expect("written");
    let ignore = dir.path().join("config.triad");
    std::fs::write(&ignore, "diff-ignore-blank-lines = true\n").expect("written");
    let diff = |config: Option<&std::path::Path>, json: bool| {
        let mut command = command();
        if let Some(config) = config {
            command.env("TRIAD_CONFIG", config);
        }
        command
            .arg("diff")
            .args(["--inspect".as_ref(), left.as_os_str(), right.as_os_str()])
            .args(json.then_some("--json"))
            .output()
            .expect("binary runs")
    };
    let counted = diff(None, false);
    assert_eq!(
        String::from_utf8_lossy(&counted.stdout),
        "unchanged left 0..1 right 0..1\n\
         changed left 1..2 right 1..1\n\
         unchanged left 2..3 right 1..2\n\
         changed left 3..3 right 2..3\n\
         changes: 2\n"
    );
    assert_eq!(counted.status.code(), Some(1));
    let ignored = diff(Some(&ignore), false);
    assert_eq!(
        String::from_utf8_lossy(&ignored.stdout),
        "unchanged left 0..1 right 0..1\n\
         ignored left 1..2 right 1..1\n\
         unchanged left 2..3 right 1..2\n\
         ignored left 3..3 right 2..3\n\
         changes: 0\n"
    );
    assert_eq!(ignored.status.code(), Some(0), "equal but for blank lines");
    let json: serde_json::Value =
        serde_json::from_slice(&diff(Some(&ignore), true).stdout).expect("json");
    assert_eq!(json["changes"], 0);
    assert_eq!(
        json["regions"][1],
        serde_json::json!({"kind": "ignored", "left": [1, 2], "right": [1, 1]})
    );
    std::fs::write(&right, "a\nc\n\n").expect("written");
    assert_eq!(diff(Some(&ignore), false).status.code(), Some(1), "a change beside blank lines");
}

#[test]
fn inspect_merges_a_side_that_only_changed_case_when_ignore_case_is_on() {
    let texts = ["A\nB\nC\n", "a\nb\nc\n", "A\nX\nC\n"];
    assert_eq!(inspect_texts("", "", texts).status.code(), Some(CONFLICTS_EXIT));
    let ignoring = inspect_texts("ignore-case = true\n", "", texts);
    assert_eq!(ignoring.status.code(), Some(0), "{}", String::from_utf8_lossy(&ignoring.stdout));
}

#[test]
fn diff_inspect_cuts_each_ignore_pattern_before_comparing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let left = dir.path().join("left.txt");
    let right = dir.path().join("right.txt");
    std::fs::write(&left, "x = 1; // one\nid 17\nz\n").expect("written");
    std::fs::write(&right, "x = 1; // two\nid 18\nw\n").expect("written");
    let config = dir.path().join("config.triad");
    std::fs::write(&config, "ignore-pattern = //.*\nignore-pattern = \\d+\n").expect("written");
    let diff = |config: Option<&std::path::Path>| {
        let mut command = command();
        if let Some(config) = config {
            command.env("TRIAD_CONFIG", config);
        }
        command
            .arg("diff")
            .args(["--inspect".as_ref(), left.as_os_str(), right.as_os_str()])
            .output()
            .expect("binary runs")
    };
    assert_eq!(
        String::from_utf8_lossy(&diff(None).stdout),
        "changed left 0..3 right 0..3\nchanges: 1\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&diff(Some(&config)).stdout),
        "unchanged left 0..2 right 0..2\n\
         changed left 2..3 right 2..3\n\
         changes: 1\n"
    );
}

#[test]
fn a_bad_ignore_pattern_is_reported_with_its_line_and_the_run_goes_on() {
    let dir = tempfile::tempdir().expect("tempdir");
    let config = dir.path().join("config.triad");
    std::fs::write(&config, "ignore-pattern = (\n").expect("written");
    let (left, right) = (dir.path().join("l.txt"), dir.path().join("r.txt"));
    std::fs::write(&left, "a\n").expect("written");
    std::fs::write(&right, "a\n").expect("written");
    let out = command()
        .env("TRIAD_CONFIG", &config)
        .arg("diff")
        .args(["--inspect".as_ref(), left.as_os_str(), right.as_os_str()])
        .output()
        .expect("binary runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.ends_with("config.triad:1: ignore-pattern: `(` is not a regular expression\n"),
        "{stderr}"
    );
    assert_eq!(out.status.code(), Some(0), "equal files");
}

/// `inspect` on `base`, `left` and `right`, written to files named with `extension`, with a
/// settings file holding `settings`.
fn inspect_texts(settings: &str, extension: &str, [base, left, right]: [&str; 3]) -> Output {
    let dir = tempfile::tempdir().expect("tempdir");
    let config = dir.path().join("config.triad");
    std::fs::write(&config, settings).expect("written");
    let files = [("base", base), ("left", left), ("right", right)].map(|(name, text)| {
        let path = dir.path().join(format!("{name}{extension}"));
        std::fs::write(&path, text).expect("written");
        path
    });
    command().env("TRIAD_CONFIG", &config).arg("inspect").args(files).output().expect("binary runs")
}

#[test]
fn inspect_refines_as_the_settings_file_says() {
    // Two shared leading lines: refinement splits them off; `refine-conflicts = false` keeps them in
    // the conflict, as `git merge-file --diff3` does.
    let texts = ["a\nb\nd\n", "a\nS1\nS2\nL\nd\n", "a\nS1\nS2\nR\nd\n"];
    let unrefined = inspect_texts("refine-conflicts = false\n", "", texts);
    assert_eq!(unrefined.status.code(), Some(CONFLICTS_EXIT));
    assert_eq!(
        String::from_utf8_lossy(&unrefined.stdout),
        "unchanged base 0..1 left 0..1 right 0..1\n\
         conflict base 1..2 left 1..4 right 1..4\n\
         unchanged base 2..3 left 4..5 right 4..5\n\
         conflicts: 1\n"
    );
    let refined = inspect_texts("", "", texts);
    assert_eq!(
        String::from_utf8_lossy(&refined.stdout),
        "unchanged base 0..1 left 0..1 right 0..1\n\
         both-same base 1..1 left 1..3 right 1..3\n\
         conflict base 1..2 left 3..4 right 3..4\n\
         unchanged base 2..3 left 4..5 right 4..5\n\
         conflicts: 1\n"
    );
}

#[test]
fn inspect_keeps_syntax_boundaries_as_the_settings_file_says() {
    // fixtures/core/syntax-boundaries-keep-a-shared-brace-whole: the boundaries keep deep
    // refinement from splitting at the shared `}`, so one conflict spans the body.
    let case = |file| {
        std::fs::read_to_string(fixture("syntax-boundaries-keep-a-shared-brace-whole", file))
            .expect("fixture")
    };
    let (base, left, right) = (case("base"), case("left"), case("right"));
    let result = inspect_texts(
        "refine-conflicts = \"deep\"\nsyntax-boundaries = true\n",
        ".rs",
        [&base, &left, &right],
    );
    assert_eq!(String::from_utf8_lossy(&result.stderr), "");
    assert_eq!(
        String::from_utf8_lossy(&result.stdout),
        "unchanged base 0..1 left 0..1 right 0..1\n\
         conflict base 1..2 left 1..5 right 1..5\n\
         unchanged base 2..3 left 5..6 right 5..6\n\
         conflicts: 1\n"
    );
}

#[test]
fn diff_inspect_of_two_directories_lists_the_changed_files() {
    let root = tempfile::tempdir().expect("tempdir");
    let (left, right) = (root.path().join("l"), root.path().join("r"));
    for dir in [&left, &right] {
        std::fs::create_dir(dir).expect("dir");
    }
    std::fs::write(left.join("a.txt"), "1\n").expect("written");
    std::fs::write(right.join("a.txt"), "1\n").expect("written");
    let same = triad(&["diff".as_ref(), "--inspect".as_ref(), left.as_os_str(), right.as_os_str()]);
    assert_eq!(String::from_utf8_lossy(&same.stdout), "files: 0\n");
    assert_eq!(same.status.code(), Some(0));
    std::fs::write(right.join("a.txt"), "2\n").expect("written");
    let differ =
        triad(&["diff".as_ref(), "--inspect".as_ref(), left.as_os_str(), right.as_os_str()]);
    assert_eq!(String::from_utf8_lossy(&differ.stdout), "modified text a.txt\nfiles: 1\n");
    assert_eq!(differ.status.code(), Some(1));
}

#[test]
fn diff_inspect_of_a_directory_and_a_file_exits_3() {
    let root = tempfile::tempdir().expect("tempdir");
    let file = root.path().join("f");
    std::fs::write(&file, "x\n").expect("written");
    let mixed =
        triad(&["diff".as_ref(), "--inspect".as_ref(), root.path().as_os_str(), file.as_os_str()]);
    assert_eq!(mixed.status.code(), Some(ERROR_EXIT));
    assert_eq!(
        String::from_utf8_lossy(&mixed.stderr),
        format!(
            "triad-merge: diff takes two files or two directories: {} is a directory, {} is not\n",
            root.path().display(),
            file.display()
        )
    );
    assert_eq!(mixed.stdout, b"");
}

#[test]
fn diff_inspect_without_a_path_lists_the_working_copy_s_changes() {
    let fixture = vcs_git::testing::Fixture::new();
    fixture.commit("one", &[("a.txt", b"1\n"), ("sub/b.txt", b"b\n")]);
    fixture.stage(&[("a.txt", b"1\n"), ("sub/b.txt", b"b\n")]);
    fixture.write("a.txt", b"1\n");
    fixture.write("sub/b.txt", b"b\n");
    let inspect = |args: &[&str]| {
        command()
            .arg("diff")
            .arg("--inspect")
            .args(args)
            .current_dir(fixture.root().join("sub"))
            .output()
            .expect("binary runs")
    };
    let clean = inspect(&[]);
    assert_eq!(String::from_utf8_lossy(&clean.stderr), "");
    assert_eq!(String::from_utf8_lossy(&clean.stdout), "files: 0\n");
    assert_eq!(clean.status.code(), Some(0));
    fixture.write("sub/b.txt", b"changed\n");
    let changed = inspect(&[]);
    // Paths are relative to the repository's root, wherever the run starts.
    assert_eq!(String::from_utf8_lossy(&changed.stdout), "modified text sub/b.txt\nfiles: 1\n");
    assert_eq!(changed.status.code(), Some(1));
    let json = inspect(&["--json"]);
    let value: serde_json::Value = serde_json::from_slice(&json.stdout).expect("stdout is JSON");
    assert_eq!(value["command"], "diff-changes");
    assert_eq!(value["changes"], 1);
    assert_eq!(value["files"][0]["path"], "sub/b.txt");
    let unknown = inspect(&["--rev", "nope"]);
    assert_eq!(String::from_utf8_lossy(&unknown.stderr), "triad-merge: unknown revision nope\n");
    assert_eq!(unknown.status.code(), Some(ERROR_EXIT));
}

#[test]
fn diff_inspect_without_a_path_outside_a_repository_exits_3() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dir = dunce::canonicalize(dir.path()).expect("canonical");
    let result =
        command().args(["diff", "--inspect"]).current_dir(&dir).output().expect("binary runs");
    assert_eq!(result.status.code(), Some(ERROR_EXIT));
    assert_eq!(
        String::from_utf8_lossy(&result.stderr),
        format!("triad-merge: {} is not inside a git or jj repository\n", dir.display())
    );
    assert_eq!(result.stdout, b"");
}

#[test]
fn diff_inspect_prints_a_rename_with_both_paths() {
    let root = tempfile::tempdir().expect("tempdir");
    let (left, right) = (root.path().join("l"), root.path().join("r"));
    for dir in [&left, &right] {
        std::fs::create_dir(dir).expect("dir");
    }
    std::fs::write(left.join("old.txt"), "1\n2\n3\n4\n").expect("written");
    std::fs::create_dir(right.join("sub")).expect("dir");
    std::fs::write(right.join("sub").join("new.txt"), "1\n2\n3\n5\n").expect("written");
    let text = triad(&["diff".as_ref(), "--inspect".as_ref(), left.as_os_str(), right.as_os_str()]);
    assert_eq!(
        String::from_utf8_lossy(&text.stdout),
        "renamed text old.txt => sub/new.txt\nfiles: 1\n"
    );
    assert_eq!(text.status.code(), Some(1));
    let json = triad(&[
        "diff".as_ref(),
        "--inspect".as_ref(),
        "--json".as_ref(),
        left.as_os_str(),
        right.as_os_str(),
    ]);
    let value: serde_json::Value = serde_json::from_slice(&json.stdout).expect("stdout is JSON");
    assert_eq!(
        value["files"],
        serde_json::json!([
            { "path": "sub/new.txt", "change": "renamed", "from": "old.txt", "content": "text" }
        ])
    );
}

#[test]
fn diff_inspect_prints_a_copy_with_its_source() {
    let root = tempfile::tempdir().expect("tempdir");
    let (left, right) = (root.path().join("l"), root.path().join("r"));
    for dir in [&left, &right] {
        std::fs::create_dir(dir).expect("dir");
    }
    std::fs::write(left.join("a.txt"), "1\n2\n3\n4\n").expect("written");
    std::fs::write(right.join("a.txt"), "1\n2\n3\n5\n").expect("written");
    std::fs::write(right.join("b.txt"), "1\n2\n3\n6\n").expect("written");
    let text = triad(&["diff".as_ref(), "--inspect".as_ref(), left.as_os_str(), right.as_os_str()]);
    assert_eq!(
        String::from_utf8_lossy(&text.stdout),
        "modified text a.txt\ncopied text a.txt => b.txt\nfiles: 2\n"
    );
    assert_eq!(text.status.code(), Some(1));
    let json = triad(&[
        "diff".as_ref(),
        "--inspect".as_ref(),
        "--json".as_ref(),
        left.as_os_str(),
        right.as_os_str(),
    ]);
    let value: serde_json::Value = serde_json::from_slice(&json.stdout).expect("stdout is JSON");
    assert_eq!(
        value["files"],
        serde_json::json!([
            { "path": "a.txt", "change": "modified", "content": "text" },
            { "path": "b.txt", "change": "copied", "from": "a.txt", "content": "text" }
        ])
    );
}

#[test]
fn the_directory_demo_lists_what_its_readme_says() {
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/demo/dirs");
    let (left, right) = (demo.join("left"), demo.join("right"));
    let result =
        triad(&["diff".as_ref(), "--inspect".as_ref(), left.as_os_str(), right.as_os_str()]);
    assert_eq!(String::from_utf8_lossy(&result.stderr), "");
    assert_eq!(
        String::from_utf8_lossy(&result.stdout),
        "added binary assets/icon.png\n\
         modified binary assets/logo.png\n\
         added text docs/design.md\n\
         deleted text docs/notes.md\n\
         added text invoice/cli.py\n\
         renamed text invoice/util.py => invoice/helpers.py\n\
         renamed text invoice/parser.py => invoice/io/parser.py\n\
         copied text invoice/totals.py => invoice/summary.py\n\
         modified text invoice/totals.py\n\
         deleted text legacy.txt\n\
         added undecodable names-bad-mark.txt\n\
         added text names-latin1.txt\n\
         files: 12\n"
    );
    assert_eq!(result.status.code(), Some(1));
}

#[test]
fn the_moved_demo_finds_what_its_readme_says() {
    // Expected lines from `script/gen-moved-demo --layout`: two header lines, then blocks of
    // four lines each.
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/demo");
    let [base, left, right] = ["base", "left", "right"].map(|n| demo.join(format!("moved_{n}.py")));
    let dir = tempfile::tempdir().unwrap();
    let result = command()
        .current_dir(dir.path())
        .args([
            "inspect".as_ref(),
            "--json".as_ref(),
            base.as_os_str(),
            left.as_os_str(),
            right.as_os_str(),
        ])
        .output()
        .expect("binary runs");
    assert_eq!(String::from_utf8_lossy(&result.stderr), "");
    assert_eq!(result.status.code(), Some(1), "tax_rate conflicts");
    let value: serde_json::Value = serde_json::from_slice(&result.stdout).expect("stdout is JSON");
    assert_eq!(value["conflicts"], 1);
    assert_eq!(
        value["moves"],
        serde_json::json!([
            { "side": "left", "base": [6, 10], "lines": [58, 62] },
            { "side": "left", "base": [14, 18], "lines": [30, 34] },
            { "side": "left", "base": [22, 26], "lines": [42, 46] },
            { "side": "left", "base": [30, 34], "lines": [50, 54] },
            { "side": "right", "base": [22, 26], "lines": [42, 46] },
            { "side": "right", "base": [30, 34], "lines": [58, 62] },
            { "side": "right", "base": [38, 42], "lines": [2, 6] }
        ])
    );
    assert_eq!(
        value["duplicates"],
        serde_json::json!([
            { "left": [34, 38], "right": [66, 70] },
            { "left": [50, 54], "right": [58, 62] }
        ])
    );
}

#[test]
fn diff_inspect_unified_prints_a_patch_and_follows_diff_exit_codes() {
    let base = fixture("clean-merge", "base");
    let left = fixture("clean-merge", "left");
    let differ = triad(&[
        "diff".as_ref(),
        "--inspect".as_ref(),
        "--unified=1".as_ref(),
        base.as_os_str(),
        left.as_os_str(),
    ]);
    assert_eq!(String::from_utf8_lossy(&differ.stderr), "");
    assert_eq!(differ.status.code(), Some(1));
    // `clean-merge`: base `a b c`, left `A b c`.
    assert_eq!(
        String::from_utf8_lossy(&differ.stdout),
        format!("--- {}\n+++ {}\n@@ -1,2 +1,2 @@\n-a\n+A\n b\n", base.display(), left.display())
    );
    let same = triad(&[
        "diff".as_ref(),
        "--inspect".as_ref(),
        "--unified".as_ref(),
        base.as_os_str(),
        base.as_os_str(),
    ]);
    assert_eq!((same.status.code(), same.stdout.len()), (Some(0), 0));
}

#[test]
fn diff_inspect_unified_into_a_pipe_keeps_every_byte_so_the_patch_applies() {
    // CRLF endings and a no-break space: escaped, `git apply` would find no such lines.
    let root = tempfile::tempdir().expect("tempdir");
    let (left, right) = (root.path().join("l"), root.path().join("r"));
    std::fs::write(&left, "a\u{A0}b\r\nc\r\n").expect("left");
    std::fs::write(&right, "a\u{A0}b\r\nC\r\n").expect("right");
    let out = triad(&[
        "diff".as_ref(),
        "--inspect".as_ref(),
        "--unified".as_ref(),
        left.as_os_str(),
        right.as_os_str(),
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!(
            "--- {}\n+++ {}\n@@ -1,2 +1,2 @@\n a\u{A0}b\r\n-c\r\n+C\r\n",
            left.display(),
            right.display()
        )
    );
}

#[test]
fn diff_inspect_unified_of_a_stray_byte_keeps_both_sides_bytes() {
    // Right's FF is not UTF-8, so right reads as Windows-1252; left's `café` must read the
    // same way, or line 1 would differ and the patch would rewrite C3 A9.
    let root = tempfile::tempdir().expect("tempdir");
    let (left, right) = (root.path().join("l"), root.path().join("r"));
    std::fs::write(&left, b"caf\xC3\xA9\nx\n").expect("left");
    std::fs::write(&right, b"caf\xC3\xA9\ny\xFF\n").expect("right");
    let out = triad(&[
        "diff".as_ref(),
        "--inspect".as_ref(),
        "--unified".as_ref(),
        left.as_os_str(),
        right.as_os_str(),
    ]);
    assert_eq!(out.status.code(), Some(1));
    let mut expected = format!("--- {}\n+++ {}\n", left.display(), right.display()).into_bytes();
    expected.extend_from_slice(b"@@ -1,2 +1,2 @@\n caf\xC3\xA9\n-x\n+y\xFF\n");
    assert_eq!(String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&expected));
    assert_eq!(out.stdout, expected);
}

#[test]
fn diff_inspect_unified_of_two_directories_exits_3() {
    let root = tempfile::tempdir().expect("tempdir");
    let (left, right) = (root.path().join("l"), root.path().join("r"));
    for dir in [&left, &right] {
        std::fs::create_dir(dir).expect("dir");
    }
    let result = triad(&[
        "diff".as_ref(),
        "--inspect".as_ref(),
        "--unified".as_ref(),
        left.as_os_str(),
        right.as_os_str(),
    ]);
    assert_eq!(result.status.code(), Some(ERROR_EXIT));
    assert_eq!(
        String::from_utf8_lossy(&result.stderr),
        "triad-merge: --unified needs two files, not two directories\n"
    );
    assert_eq!(result.stdout.len(), 0);
}
