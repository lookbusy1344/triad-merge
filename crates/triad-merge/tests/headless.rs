//! `triad-merge --headless` on the hand-written fixtures in `fixtures/core`, and its errors.
//!
//! Each fixture directory holds `base`, `left`, `right`, the `expected` output bytes, the
//! `exit` code, and optionally `args`, one extra argument per line, and `config`, the config
//! file the merge reads.

use std::fs;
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
/// Fixture directories in `fixtures/core`. A new one must be added here.
const CASES: [&str; 22] = [
    "add-add-conflict",
    "add-add-takes-left-encoding",
    "all-empty",
    "clean-merge",
    "conflict-bare-markers",
    "conflict-crlf",
    "conflict-labels",
    "conflict-left-label-only",
    "conflict-no-final-newline",
    "deep-refine-splits-at-a-shared-brace",
    "line-ending-base",
    "line-ending-lf",
    "marker-length-9",
    "same-change-both-sides",
    "syntax-boundaries-keep-a-shared-brace-whole",
    "syntax-boundaries-keep-a-string-word-merge-whole",
    "syntax-boundaries-need-a-known-language",
    "utf16le-bom-kept",
    "utf8-bom-kept",
    "whitespace-none-adjacent-conflict",
    "whitespace-trailing-avoids-conflict",
    "word-merge-inside-a-string",
];
const ERROR_EXIT: i32 = 3;
/// What git or jj may leave in the output file before calling the tool. triad ignores it.
const STALE_OUTPUT: &str = "<<<<<<< stale\n";

const MIB: u64 = 1024 * 1024;

/// A headless merge in `dir` under `config` of `a` as base and right, and the left that
/// `write_left` writes; gives the run, left's path and the output's.
fn merge_in(
    dir: &Path,
    config: Option<&str>,
    write_left: impl FnOnce(&Path),
) -> (Output, PathBuf, PathBuf) {
    merge_with(dir, config, &[], write_left)
}

/// [`merge_in`] with `args` before the files.
fn merge_with(
    dir: &Path,
    config: Option<&str>,
    args: &[&str],
    write_left: impl FnOnce(&Path),
) -> (Output, PathBuf, PathBuf) {
    let [base, left, right, output] = ["base", "left", "right", "output"].map(|f| dir.join(f));
    fs::write(&base, b"a\n").expect("base");
    write_left(&left);
    fs::write(&right, b"a\n").expect("right");
    fs::write(&output, b"keep\r\n").expect("output");
    let mut command = command();
    if let Some(config) = config {
        let path = dir.join("config.triad");
        fs::write(&path, config).expect("config");
        command.env("TRIAD_CONFIG", path);
    }
    let result = command
        .args(args)
        .args([Path::new("--headless"), &base, &left, &right, &output])
        .output()
        .expect("headless run");
    (result, left, output)
}

#[test]
fn an_input_past_256_mib_exits_3_and_keeps_the_output_bytes() {
    let dir = tempfile::tempdir().expect("test files");
    let sparse = |left: &Path| {
        fs::File::create(left).expect("left").set_len(256 * MIB + 1).expect("sparse left");
    };
    let (result, left, output) = merge_in(dir.path(), None, sparse);
    assert_eq!(result.status.code(), Some(ERROR_EXIT));
    assert_eq!(result.stdout, b"");
    assert_eq!(
        String::from_utf8(result.stderr).expect("UTF-8 error"),
        format!(
            "triad-merge: cannot read {}: the file holds 268435457 bytes or more, past the 256 MiB limit (max-file-size-mib)\n",
            left.display(),
        )
    );
    assert_eq!(fs::read(output).expect("output remains readable"), b"keep\r\n");
}

#[test]
fn max_file_size_mib_sets_the_largest_input() {
    let dir = tempfile::tempdir().expect("test files");
    let config = Some("max-file-size-mib = 1\n");
    // 2^19 lines of `a\n` fill 1 MiB.
    let lines = "a\n".repeat(1 << 19);
    let (at, _, output) = merge_in(dir.path(), config, |left| fs::write(left, &lines).unwrap());
    assert_eq!(at.status.code(), Some(0), "{at:?}");
    assert_eq!(fs::read(&output).expect("output"), lines.as_bytes());
    let past_limit = |left: &Path| fs::write(left, format!("{lines}b")).unwrap();
    let (past, left, output) = merge_in(dir.path(), config, past_limit);
    assert_eq!(past.status.code(), Some(ERROR_EXIT));
    assert_eq!(
        String::from_utf8(past.stderr).expect("UTF-8 error"),
        format!(
            "triad-merge: cannot read {}: the file holds 1048577 bytes or more, past the 1 MiB limit (max-file-size-mib)\n",
            left.display(),
        )
    );
    assert_eq!(fs::read(output).expect("output remains readable"), b"keep\r\n");
}

#[test]
fn the_flag_sets_the_largest_input_over_the_config() {
    let dir = tempfile::tempdir().expect("test files");
    // 2^19 lines of `a\n` fill 1 MiB; one byte more passes a 1 MiB limit.
    let past_one_mib = format!("{}b", "a\n".repeat(1 << 19));
    let write = |left: &Path| fs::write(left, &past_one_mib).unwrap();
    let config = Some("max-file-size-mib = 1\n");
    let (over, _, output) = merge_with(dir.path(), config, &["--max-file-size-mib=2"], write);
    assert_eq!(over.status.code(), Some(0), "{over:?}");
    assert_eq!(fs::read(&output).expect("output"), past_one_mib.as_bytes());
    let (past, left, output) = merge_with(dir.path(), None, &["--max-file-size-mib=1"], write);
    assert_eq!(past.status.code(), Some(ERROR_EXIT));
    assert_eq!(
        String::from_utf8(past.stderr).expect("UTF-8 error"),
        format!(
            "triad-merge: cannot read {}: the file holds 1048577 bytes or more, past the 1 MiB limit (max-file-size-mib)\n",
            left.display(),
        )
    );
    assert_eq!(fs::read(output).expect("output remains readable"), b"keep\r\n");
}

#[test]
fn a_commands_file_reads_under_the_default_below_it() {
    let dir = tempfile::tempdir().expect("test files");
    // 2 MiB of blank lines, which apply as no command, then a pick of the right side, `a`,
    // where the automatic merge takes left's `l`.
    let blank = " ".repeat(1023) + "\n";
    let commands = dir.path().join("commands.jsonl");
    let take = r#"{"Pick":{"region":0,"sources":[{"Side":1}]}}"#;
    fs::write(&commands, blank.repeat(2048) + take + "\n").expect("commands");
    let flags = ["--max-file-size-mib=1", "--commands", commands.to_str().expect("UTF-8 path")];
    let (run, _, output) = merge_with(dir.path(), None, &flags, |left| {
        fs::write(left, b"l\n").unwrap();
    });
    assert_eq!(run.status.code(), Some(0), "{run:?}");
    assert_eq!(fs::read(output).expect("output"), b"a\n");
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/core")
}

fn triad(args: &[&Path]) -> Output {
    command().args(args).output().expect("binary runs")
}

fn stderr(result: &Output) -> String {
    String::from_utf8_lossy(&result.stderr).into_owned()
}

#[test]
fn a_huge_marker_length_is_a_usage_error_and_writes_nothing() {
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/demo");
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.txt");
    let length = usize::MAX.to_string();
    let result = triad(&[
        &demo.join("base.txt"),
        &demo.join("left.txt"),
        &demo.join("right.txt"),
        Path::new("-o"),
        &output,
        Path::new("--marker-length"),
        Path::new(&length),
    ]);
    assert_eq!(result.status.code(), Some(ERROR_EXIT), "{}", stderr(&result));
    assert!(stderr(&result).contains("must be at most 65536"), "{}", stderr(&result));
    assert!(!output.exists());
}

#[test]
fn every_fixture_directory_is_listed() {
    let mut found: Vec<String> = fs::read_dir(fixtures())
        .expect("fixtures list")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    found.sort();
    assert_eq!(found, CASES);
}

#[test]
fn headless_merges_match_the_fixtures() {
    for case in CASES {
        let dir = fixtures().join(case);
        let tmp = tempfile::tempdir().expect("tempdir");
        let output = tmp.path().join("out");
        fs::write(&output, STALE_OUTPUT).expect("stale output");
        let extra = fs::read_to_string(dir.join("args")).unwrap_or_default();
        let mut command = command();
        // Outside any repository, so `auto` gives git's semantics, which the fixtures hold,
        // in a jj checkout as in a git one.
        command.current_dir(tmp.path());
        let config = dir.join("config");
        if config.exists() {
            command.env("TRIAD_CONFIG", config);
        }
        let result = command
            .arg("--headless")
            .args(["base", "left", "right"].map(|f| dir.join(f)))
            .arg("-o")
            .arg(&output)
            .args(extra.lines())
            .output()
            .expect("binary runs");
        let exit: i32 = fs::read_to_string(dir.join("exit"))
            .expect("exit file")
            .trim()
            .parse()
            .expect("exit code");
        assert_eq!(stderr(&result), "", "{case}: stderr");
        assert_eq!(result.status.code(), Some(exit), "{case}: exit code");
        assert_eq!(
            fs::read(&output).expect("output"),
            fs::read(dir.join("expected")).expect("expected"),
            "{case}: output bytes"
        );
    }
}

#[test]
fn the_positional_output_works_headless() {
    let dir = fixtures().join("clean-merge");
    let tmp = tempfile::tempdir().expect("tempdir");
    let output = tmp.path().join("out");
    let files = ["base", "left", "right"].map(|f| dir.join(f));
    let result = triad(&[Path::new("--headless"), &files[0], &files[1], &files[2], &output]);
    assert_eq!(stderr(&result), "");
    assert_eq!(result.status.code(), Some(0));
    assert_eq!(fs::read(&output).expect("output"), b"A\nb\nC\n");
}

/// Merge `base`, `left` and `right`, written into a temporary directory, headless.
fn merge_bytes(base: &[u8], left: &[u8], right: &[u8]) -> (Output, tempfile::TempDir) {
    let tmp = tempfile::tempdir().expect("tempdir");
    for (name, bytes) in [("base", base), ("left", left), ("right", right)] {
        fs::write(tmp.path().join(name), bytes).expect("input");
    }
    fs::write(tmp.path().join("out"), STALE_OUTPUT).expect("stale output");
    let p = |f: &str| tmp.path().join(f);
    let result = triad(&[
        Path::new("--headless"),
        &p("base"),
        &p("left"),
        &p("right"),
        Path::new("-o"),
        &p("out"),
    ]);
    (result, tmp)
}

fn assert_failed(result: &Output, stderr_text: &str) {
    assert_eq!(stderr(result), stderr_text);
    assert_eq!(result.status.code(), Some(ERROR_EXIT));
    assert_eq!(result.stdout, b"");
}

#[test]
fn a_bad_line_ending_in_the_config_file_is_reported_and_the_merge_keeps_the_endings() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let config = tmp.path().join("config.triad");
    fs::write(&config, "output-line-ending = bogus\n").expect("config");
    let dir = fixtures().join("clean-merge");
    let output = tmp.path().join("out");
    let files = ["base", "left", "right"].map(|f| dir.join(f));
    let result = command()
        .env("TRIAD_CONFIG", &config)
        .arg("--headless")
        .args(&files)
        .arg(&output)
        .output()
        .expect("binary runs");
    assert_eq!(
        stderr(&result),
        format!(
            "triad-merge: {}:1: output-line-ending = bogus: expected keep, base, lf or crlf\n",
            config.display()
        )
    );
    assert_eq!(result.status.code(), Some(0));
    assert_eq!(fs::read(&output).expect("output"), b"A\nb\nC\n");
}

#[test]
fn a_config_key_is_no_flag_and_writes_nothing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let dir = fixtures().join("clean-merge");
    let output = tmp.path().join("out");
    fs::write(&output, STALE_OUTPUT).expect("stale output");
    let files = ["base", "left", "right"].map(|f| dir.join(f));
    let result = triad(&[
        Path::new("--headless"),
        Path::new("--output-line-ending=lf"),
        &files[0],
        &files[1],
        &files[2],
        &output,
    ]);
    assert_eq!(result.status.code(), Some(ERROR_EXIT));
    assert!(
        stderr(&result).contains("unexpected argument '--output-line-ending'"),
        "{}",
        stderr(&result)
    );
    assert_eq!(fs::read(&output).expect("output"), STALE_OUTPUT.as_bytes());
}

#[test]
fn binary_input_fails_with_3_and_writes_nothing() {
    let (result, tmp) = merge_bytes(b"a\n", b"a\0\n", b"a\n");
    assert_failed(
        &result,
        &format!(
            "triad-merge: {}: binary file: a NUL byte within the first 8000 bytes\n",
            tmp.path().join("left").display()
        ),
    );
    assert_eq!(fs::read(tmp.path().join("out")).expect("output"), STALE_OUTPUT.as_bytes());
}

#[test]
fn invalid_utf8_after_a_utf8_mark_fails_with_3_and_writes_nothing() {
    let (result, tmp) = merge_bytes(b"a\n", b"a\n", b"\xEF\xBB\xBFa\xff\n");
    assert_failed(
        &result,
        &format!("triad-merge: {}: invalid UTF-8 at byte 4\n", tmp.path().join("right").display()),
    );
    assert_eq!(fs::read(tmp.path().join("out")).expect("output"), STALE_OUTPUT.as_bytes());
}

#[test]
fn text_that_is_not_utf8_merges_as_windows_1252_and_keeps_its_bytes() {
    // Latin-1 `é` on every side, curly quotes on the right: each side changes its own line,
    // so the merge takes both changes, as `git merge-file` does on the bytes.
    let (result, tmp) = merge_bytes(
        b"caf\xe9\nx\nend\n",
        b"caf\xe9 au lait\nx\nend\n",
        b"caf\xe9\nx\n\x93end\x94\n",
    );
    assert_eq!(stderr(&result), "");
    assert_eq!(result.status.code(), Some(0));
    assert_eq!(
        fs::read(tmp.path().join("out")).expect("output"),
        b"caf\xe9 au lait\nx\n\x93end\x94\n"
    );
}

#[test]
fn a_character_windows_1252_cannot_hold_fails_with_3_and_writes_nothing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    for name in ["base", "left", "right"] {
        fs::write(tmp.path().join(name), b"caf\xe9\n").expect("input");
    }
    fs::write(tmp.path().join("out"), STALE_OUTPUT).expect("stale output");
    // Type `ł` at the start of the result.
    let commands = "{\"Edit\":[{\"range\":{\"start\":0,\"end\":0},\"text\":\"ł\"}]}\n";
    fs::write(tmp.path().join("commands"), commands).expect("command file");
    let p = |f: &str| tmp.path().join(f);
    let result = triad(&[
        Path::new("--headless"),
        &p("base"),
        &p("left"),
        &p("right"),
        Path::new("-o"),
        &p("out"),
        Path::new("--commands"),
        &p("commands"),
    ]);
    assert_failed(
        &result,
        &format!(
            "triad-merge: cannot save {}: Windows-1252 cannot hold 'ł' (U+0142) on line 1\n",
            p("out").display()
        ),
    );
    assert_eq!(fs::read(p("out")).expect("output"), STALE_OUTPUT.as_bytes());
}

#[test]
fn a_missing_input_fails_with_3() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let missing = tmp.path().join("nope");
    let output = tmp.path().join("out");
    let result = triad(&[Path::new("--headless"), &missing, &missing, &missing, &output]);
    let text = stderr(&result);
    // The OS words the reason; the prefix and the path are triad's.
    assert!(
        text.starts_with(&format!("triad-merge: cannot read {}: ", missing.display())),
        "{text}"
    );
    assert_eq!(result.status.code(), Some(ERROR_EXIT));
    assert!(!output.exists());
}

#[test]
fn an_output_in_a_missing_directory_fails_with_3() {
    let dir = fixtures().join("clean-merge");
    let tmp = tempfile::tempdir().expect("tempdir");
    let output = tmp.path().join("missing").join("out");
    let files = ["base", "left", "right"].map(|f| dir.join(f));
    let result = triad(&[Path::new("--headless"), &files[0], &files[1], &files[2], &output]);
    let text = stderr(&result);
    assert!(
        text.starts_with(&format!("triad-merge: cannot write {}: ", output.display())),
        "{text}"
    );
    assert_eq!(result.status.code(), Some(ERROR_EXIT));
}

#[test]
fn bad_arguments_fail_with_3() {
    let result = triad(&[Path::new("--marker-length"), Path::new("0")]);
    let text = stderr(&result);
    assert!(text.starts_with("error: invalid value '0' for '--marker-length <N>'"), "{text}");
    assert_eq!(result.status.code(), Some(ERROR_EXIT));
}

#[test]
fn version_prints_to_stdout_and_exits_0() {
    let result = triad(&[Path::new("--version")]);
    assert_eq!(
        String::from_utf8_lossy(&result.stdout),
        format!("triad-merge {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(result.status.code(), Some(0));
}

#[cfg(unix)]
#[test]
fn a_linked_output_stays_a_link() {
    let dir = fixtures().join("clean-merge");
    let tmp = tempfile::tempdir().expect("tempdir");
    let (file, link) = (tmp.path().join("file"), tmp.path().join("link"));
    fs::write(&file, STALE_OUTPUT).expect("seed");
    std::os::unix::fs::symlink(&file, &link).expect("link");
    let result = command()
        .args([&dir.join("base"), &dir.join("left"), &dir.join("right"), &link])
        .arg("--headless")
        .output()
        .expect("binary runs");
    assert_eq!(result.status.code(), Some(0), "{}", stderr(&result));
    assert_eq!(fs::read_link(&link).expect("still a link"), file);
    assert_eq!(fs::read(&file).expect("read"), fs::read(dir.join("expected")).expect("expected"));
}

/// Windows forwards window forms to `triad-merge-gui` instead (tests/forward.rs).
#[cfg(not(windows))]
#[test]
fn a_merge_window_with_a_missing_input_fails_before_any_window() {
    let dir = fixtures().join("clean-merge");
    let tmp = tempfile::tempdir().expect("tempdir");
    let missing = dir.join("missing");
    let output = tmp.path().join("out");
    let result = triad(&[&dir.join("base"), &missing, &dir.join("right"), &output]);
    let text = stderr(&result);
    assert!(
        text.starts_with(&format!("triad-merge: cannot read {}: ", missing.display())),
        "{text}"
    );
    assert_eq!(result.status.code(), Some(ERROR_EXIT));
    assert!(!output.exists());
}

#[cfg(not(windows))]
#[test]
fn a_diff_window_with_a_missing_input_fails_before_any_window() {
    let dir = fixtures().join("clean-merge");
    let missing = dir.join("missing");
    let result = triad(&[Path::new("diff"), &dir.join("left"), &missing]);
    let text = stderr(&result);
    assert!(
        text.starts_with(&format!("triad-merge: cannot read {}: ", missing.display())),
        "{text}"
    );
    assert_eq!(result.status.code(), Some(ERROR_EXIT));
}

#[cfg(not(windows))]
#[test]
fn native_diff_outside_a_repository_is_refused() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let file = tmp.path().join("a.txt");
    std::fs::write(&file, "a\n").expect("the file is written");
    let dir = tmp.path().canonicalize().expect("the directory exists");
    let result = triad(&[Path::new("diff"), &file]);
    assert_failed(
        &result,
        &format!("triad-merge: {} is not inside a git or jj repository\n", dir.display()),
    );
}

#[cfg(not(windows))]
#[test]
fn native_diff_of_a_missing_file_is_refused() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let file = tmp.path().join("gone.txt");
    let result = triad(&[Path::new("diff"), &file]);
    assert_failed(
        &result,
        &format!(
            "triad-merge: cannot find {}: No such file or directory (os error 2)\n",
            file.display()
        ),
    );
}

#[test]
fn a_last_change_that_no_commit_made_is_refused_before_any_window() {
    let fixture = vcs_git::testing::Fixture::new();
    fixture.commit("one", &[("a.txt", b"a\n")]);
    let file = fixture.write("new.txt", b"new\n");
    let result = triad(&[Path::new("diff"), Path::new("--last-change"), file.as_std_path()]);
    assert_failed(&result, "triad-merge: no commit before the working copy changed new.txt\n");
}

#[test]
fn resolve_outside_a_repository_exits_3() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let dir = dunce::canonicalize(tmp.path()).expect("the directory exists");
    let result = command().arg("resolve").current_dir(&dir).output().expect("binary runs");
    assert_failed(
        &result,
        &format!("triad-merge: {} is not inside a git or jj repository\n", dir.display()),
    );
}

#[test]
fn triad_log_shows_events_on_stderr_and_in_the_log_file() {
    let dir = fixtures().join("clean-merge");
    let tmp = tempfile::tempdir().expect("tempdir");
    let logs = tmp.path().join("logs");
    let output = tmp.path().join("out");
    let result = Command::new(BINARY)
        .env("TRIAD_LOG", "info")
        .env("TRIAD_LOG_DIR", &logs)
        .arg("--headless")
        .args(["base", "left", "right"].map(|f| dir.join(f)))
        .arg(&output)
        .output()
        .expect("binary runs");
    assert_eq!(result.status.code(), Some(0));
    let line = format!(" INFO wrote the merge output={} resolved=true\n", output.display());
    assert_eq!(stderr(&result), line);
    let files: Vec<PathBuf> =
        fs::read_dir(&logs).expect("log dir").map(|e| e.expect("entry").path()).collect();
    let [file] = files.as_slice() else {
        panic!("one log file, got {files:?}");
    };
    let logged = fs::read_to_string(file).expect("log file");
    // The file adds a timestamp and the target.
    let file_line =
        format!(" INFO merge_session: wrote the merge output={} resolved=true\n", output.display());
    assert_eq!(logged.lines().count(), 1, "{logged}");
    assert!(logged.ends_with(&file_line), "{logged}");
}

/// `--headless` on `conflict-bare-markers` with `commands` written to a command file, into a
/// stale output.
fn merge_with_commands(commands: &str) -> (Output, tempfile::TempDir) {
    let dir = fixtures().join("conflict-bare-markers");
    let tmp = tempfile::tempdir().expect("tempdir");
    fs::write(tmp.path().join("commands"), commands).expect("command file");
    fs::write(tmp.path().join("out"), STALE_OUTPUT).expect("stale output");
    let result = command()
        .arg("--headless")
        .args(["base", "left", "right"].map(|f| dir.join(f)))
        .arg("-o")
        .arg(tmp.path().join("out"))
        .arg("--commands")
        .arg(tmp.path().join("commands"))
        .output()
        .expect("binary runs");
    (result, tmp)
}

#[test]
fn a_command_file_resolves_the_conflict_and_exits_0() {
    let (result, tmp) =
        merge_with_commands("{\"Pick\":{\"region\":1,\"sources\":[{\"Side\":1},{\"Side\":0}]}}\n");
    assert_eq!(stderr(&result), "");
    assert_eq!(result.status.code(), Some(0));
    assert_eq!(fs::read(tmp.path().join("out")).expect("output"), b"a\nR\nL\nc\n");
}

#[test]
fn a_bulk_pick_in_a_command_file_resolves_every_conflict() {
    let (result, tmp) = merge_with_commands(
        "{\"PickAll\":{\"scope\":\"Unresolved\",\"sources\":[{\"Side\":1}]}}\n",
    );
    assert_eq!(stderr(&result), "");
    assert_eq!(result.status.code(), Some(0));
    assert_eq!(fs::read(tmp.path().join("out")).expect("output"), b"a\nR\nc\n");
}

#[test]
fn a_command_file_that_leaves_a_conflict_writes_markers_and_exits_1() {
    let (result, tmp) = merge_with_commands("{\"Clear\":{\"region\":0}}\n");
    assert_eq!(stderr(&result), "");
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(
        fs::read(tmp.path().join("out")).expect("output"),
        b"<<<<<<<\nL\n|||||||\nb\n=======\nR\n>>>>>>>\nc\n"
    );
}

#[test]
fn a_bad_command_fails_with_3_and_writes_nothing() {
    let (result, tmp) = merge_with_commands("\"Undo\"\n{\"Clear\":{\"region\":7}}\n");
    assert_failed(
        &result,
        &format!(
            "triad-merge: {}: line 2 does not apply: no region 7: the merge has 3 regions\n",
            tmp.path().join("commands").display()
        ),
    );
    assert_eq!(fs::read(tmp.path().join("out")).expect("output"), STALE_OUTPUT.as_bytes());
}

#[test]
fn a_missing_command_file_fails_with_3_and_writes_nothing() {
    let dir = fixtures().join("clean-merge");
    let tmp = tempfile::tempdir().expect("tempdir");
    let missing = tmp.path().join("no-commands");
    let output = tmp.path().join("out");
    let result = command()
        .arg("--headless")
        .args(["base", "left", "right"].map(|f| dir.join(f)))
        .arg(&output)
        .arg("--commands")
        .arg(&missing)
        .output()
        .expect("binary runs");
    let text = stderr(&result);
    // The OS words the reason; the prefix and the path are triad's.
    assert!(
        text.starts_with(&format!("triad-merge: cannot read {}: ", missing.display())),
        "{text}"
    );
    assert_eq!(result.status.code(), Some(ERROR_EXIT));
    assert!(!output.exists());
}

mod jj_repo {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn resolve_of_a_clean_file_is_refused_before_any_window() {
        let fixture = vcs_jj::testing::Fixture::new();
        fixture.commit("one", &[("a.txt", b"a\n")]);
        fixture.check_out_to_disk();
        let result = command()
            .args(["resolve", "a.txt"])
            .current_dir(fixture.root())
            .output()
            .expect("binary runs");
        assert_failed(&result, "triad-merge: a.txt is not conflicted\n");
    }

    #[test]
    fn resolve_without_conflicts_says_so_and_exits_0() {
        let fixture = vcs_jj::testing::Fixture::new();
        fixture.commit("one", &[("a.txt", b"a\n")]);
        fixture.check_out_to_disk();
        let result =
            command().arg("resolve").current_dir(fixture.root()).output().expect("binary runs");
        assert_eq!(
            (
                result.status.code(),
                String::from_utf8_lossy(&result.stdout).as_ref(),
                stderr(&result).as_str()
            ),
            (Some(0), "no conflicted files\n", "")
        );
    }
}

/// Spec §6.1: without `--headless`, a command file that does not apply exits 3 before the
/// merge window opens, and writes nothing.
#[test]
fn a_bad_command_for_the_window_fails_with_3_before_the_window_opens() {
    let dir = fixtures().join("conflict-bare-markers");
    let tmp = tempfile::tempdir().expect("tempdir");
    fs::write(tmp.path().join("commands"), "\"Undo\"\n{\"Clear\":{\"region\":7}}\n")
        .expect("command file");
    fs::write(tmp.path().join("out"), STALE_OUTPUT).expect("stale output");
    let listing = command()
        .arg("inspect")
        .args(["base", "left", "right"].map(|f| dir.join(f)))
        .arg("--json")
        .output()
        .expect("binary runs");
    let listing: serde_json::Value = serde_json::from_slice(&listing.stdout).expect("JSON");
    let token = listing["listing"].as_str().expect("a listing");
    let result = command()
        .args(["base", "left", "right"].map(|f| dir.join(f)))
        .arg("-o")
        .arg(tmp.path().join("out"))
        .arg("--commands")
        .arg(tmp.path().join("commands"))
        .args(["--listed-at", token])
        .output()
        .expect("binary runs");
    assert_failed(
        &result,
        &format!(
            "triad-merge: {}: line 2 does not apply: no region 7: the merge has 3 regions\n",
            tmp.path().join("commands").display()
        ),
    );
    assert_eq!(fs::read(tmp.path().join("out")).expect("output"), STALE_OUTPUT.as_bytes());
}

/// Spec §6.1: the token of `inspect --json` binds `--commands` to the files that it listed.
/// Other files fail with 3, in the window before it opens and without it, and write nothing.
#[test]
fn commands_with_the_token_of_other_files_fail_with_3_before_any_write() {
    let listed = fixtures().join("conflict-bare-markers");
    let other = fixtures().join("clean-merge");
    let tmp = tempfile::tempdir().expect("tempdir");
    fs::write(tmp.path().join("commands"), "\"Undo\"\n").expect("command file");
    fs::write(tmp.path().join("out"), STALE_OUTPUT).expect("stale output");
    let listing = command()
        .arg("inspect")
        .args(["base", "left", "right"].map(|f| listed.join(f)))
        .arg("--json")
        .output()
        .expect("binary runs");
    let listing: serde_json::Value = serde_json::from_slice(&listing.stdout).expect("JSON");
    let token = listing["listing"].as_str().expect("a listing");
    for headless in [&["--headless"][..], &[]] {
        let result = command()
            .args(headless)
            .args(["base", "left", "right"].map(|f| other.join(f)))
            .arg("-o")
            .arg(tmp.path().join("out"))
            .arg("--commands")
            .arg(tmp.path().join("commands"))
            .args(["--listed-at", token])
            .output()
            .expect("binary runs");
        assert_failed(
            &result,
            &format!(
                "triad-merge: the merge differs from listing {token}; \
                 run inspect again with the -o, --title and merge flags of this merge\n"
            ),
        );
        assert_eq!(fs::read(tmp.path().join("out")).expect("output"), STALE_OUTPUT.as_bytes());
    }
}

/// Spec §6.1: `inspect` takes the `-o` and `--title` of the merge, because their names can give
/// the language (spec §4.3). Its token then fits that merge.
#[test]
fn inspect_with_the_output_or_title_of_a_merge_gives_the_token_of_that_merge() {
    // The inputs have no extension, so only `result.rs` names Rust. Its syntax boundaries keep
    // each body whole, so the merge has one conflict, at region 1.
    let dir = fixtures().join("syntax-boundaries-keep-a-shared-brace-whole");
    let tmp = tempfile::tempdir().expect("tempdir");
    let config = tmp.path().join("config.triad");
    fs::write(&config, "refine-conflicts = \"deep\"\nsyntax-boundaries = true\n").expect("config");
    let commands = tmp.path().join("commands");
    fs::write(&commands, "{\"Pick\":{\"region\":1,\"sources\":[{\"Side\":0}]}}\n")
        .expect("command file");
    let inputs = ["base", "left", "right"].map(|name| dir.join(name));
    let run = |form: &str, names: &[&str], rest: &[&str]| {
        command()
            .current_dir(tmp.path())
            .env("TRIAD_CONFIG", &config)
            .arg(form)
            .args(&inputs)
            .args(names)
            .args(rest)
            .output()
            .expect("binary runs")
    };
    let token = |names: &[&str]| {
        let listed = run("inspect", names, &["--json"]);
        assert_eq!(stderr(&listed), "");
        let listed: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("JSON");
        listed["listing"].as_str().expect("a listing").to_owned()
    };
    let merge = |names: &[&str], token: &str| {
        run("--headless", names, &["--commands", "commands", "--listed-at", token])
    };
    let unnamed = token(&[]);
    for (names, output) in
        [(&["-o", "result.rs"][..], "result.rs"), (&["-o", "out", "--title", "result.rs"], "out")]
    {
        assert_failed(
            &merge(names, &unnamed),
            &format!(
                "triad-merge: the merge differs from listing {unnamed}; \
                 run inspect again with the -o, --title and merge flags of this merge\n"
            ),
        );
        let merged = merge(names, &token(names));
        assert_eq!((merged.status.code(), stderr(&merged).as_str()), (Some(0), ""), "{names:?}");
        assert_eq!(
            fs::read(tmp.path().join(output)).expect("output"),
            fs::read(&inputs[1]).expect("left"),
            "the pick of left at the one conflict gives left"
        );
    }
}
