//! `triad-merge edit --headless`: jj's diff editor contract on one file (`PLAN-diff-editor.md`
//! §H3, §H4). jj passes the file before a change, the file after it, and a copy of the file
//! after it, which the selection replaces.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BINARY: &str = env!("CARGO_BIN_EXE_triad-merge");
const ERROR_EXIT: i32 = 3;
/// Two changes: line 2 and line 4.
const LEFT: &[u8] = b"a\nb\nc\nd\ne\n";
const RIGHT: &[u8] = b"a\nB\nc\nD\ne\n";
const DROP_FIRST: &str = r#"{"Pick":{"region":1,"sources":[{"Side":0}]}}"#;
const DROP_ALL: &str = r#"{"PickAll":{"scope":"All","sources":[{"Side":0}]}}"#;

const DROP_FILE: &str = r#"{"PickFile":{"source":{"Side":0}}}"#;

/// The three trees jj checks out for a diff editor, each with `src/a.txt`.
struct Trees {
    dir: tempfile::TempDir,
}

impl Trees {
    fn new(left: &[u8], right: &[u8]) -> Self {
        let trees = Self { dir: tempfile::tempdir().expect("trees") };
        for (side, bytes) in [("left", left), ("right", right), ("output", right)] {
            let path = trees.file(side);
            fs::create_dir_all(path.parent().expect("a directory")).expect("made");
            fs::write(path, bytes).expect("written");
        }
        trees
    }

    fn file(&self, side: &str) -> PathBuf {
        self.dir.path().join("jj-diff-Ab12Cd").join(side).join("src").join("a.txt")
    }

    /// Run the edit with `commands`, under the config file `config`.
    fn run(&self, commands: Option<&str>, config: &str) -> Output {
        let config_path = self.dir.path().join("config.triad");
        fs::write(&config_path, config).expect("config");
        let mut command = Command::new(BINARY);
        command
            .env("TRIAD_LOG_DIR", self.dir.path().join("logs"))
            .env("TRIAD_CONFIG", config_path)
            .env_remove("TRIAD_LOG")
            .current_dir(self.dir.path())
            .args(["edit", "--headless"])
            .args(["left", "right", "output"].map(|side| self.file(side)));
        if let Some(commands) = commands {
            let path = self.dir.path().join("commands");
            fs::write(&path, commands).expect("commands");
            command.arg("--commands").arg(path);
        }
        command.output().expect("runs")
    }

    /// The bytes OUTPUT holds after a run that exits with 0.
    fn selected(&self, commands: Option<&str>) -> Vec<u8> {
        let run = self.run(commands, "");
        assert_eq!(run.status.code(), Some(0), "{run:?}");
        self.output()
    }

    fn output(&self) -> Vec<u8> {
        fs::read(self.file("output")).expect("output")
    }
}

/// The message of a run that exits with 3 and leaves OUTPUT as jj wrote it.
fn refused(trees: &Trees, run: Output) -> String {
    assert_eq!(run.status.code(), Some(ERROR_EXIT), "{run:?}");
    assert_eq!(trees.output(), RIGHT, "OUTPUT is as jj wrote it");
    String::from_utf8(run.stderr).expect("UTF-8")
}

fn read_error(path: &Path) -> String {
    format!("triad-merge: cannot read {}: ", path.display())
}

#[test]
fn without_a_command_every_change_stays() {
    assert_eq!(Trees::new(LEFT, RIGHT).selected(None), RIGHT);
}

#[test]
fn a_dropped_change_takes_the_text_before_it() {
    assert_eq!(Trees::new(LEFT, RIGHT).selected(Some(DROP_FIRST)), b"a\nb\nc\nD\ne\n");
}

/// The documented line commands: drop the second added line, and bring back the first removed.
#[test]
fn lines_of_a_change_are_dropped_one_by_one() {
    let trees = Trees::new(b"a\nb1\nb2\nc\n", b"a\nB1\nB2\nc\n");
    let commands = concat!(
        r#"{"ToggleLines":{"region":1,"source":{"Side":1},"lines":{"start":1,"end":2}}}"#,
        "\n",
        r#"{"SetLines":{"region":1,"source":{"Side":0},"lines":{"start":0,"end":1},"picked":true}}"#,
        "\n",
    );
    assert_eq!(trees.selected(Some(commands)), b"a\nb1\nB1\nc\n");
}

#[test]
fn dropping_every_change_gives_the_file_before() {
    assert_eq!(Trees::new(LEFT, RIGHT).selected(Some(DROP_ALL)), LEFT);
}

#[test]
fn a_selection_replaces_what_output_held() {
    let trees = Trees::new(LEFT, RIGHT);
    fs::write(trees.file("output"), "stale\n").expect("written");
    assert_eq!(trees.selected(None), RIGHT);
}

/// The settings would hide the second change, and turn every line ending to LF.
#[test]
fn the_comparison_and_line_ending_settings_do_not_apply() {
    let (left, right) = (b"a\r\nb\r\nc\n".as_slice(), b"a\r\n  b\r\nc\r\n".as_slice());
    let trees = Trees::new(left, right);
    let config =
        "ignore-whitespace = all\ndiff-ignore-line-endings = true\noutput-line-ending = lf\n";
    let run = trees.run(None, config);
    assert_eq!((run.status.code(), run.stderr.as_slice()), (Some(0), b"".as_slice()));
    assert_eq!(trees.output(), right);
    assert_eq!(trees.run(Some(DROP_ALL), config).status.code(), Some(0));
    assert_eq!(trees.output(), left);
}

const BOM: &[u8] = b"\xEF\xBB\xBF";

#[test]
fn a_kept_change_of_encoding_gives_the_bytes_after_it() {
    // UTF-8 to UTF-16: `a`, newline, `é`, newline.
    let (left, right) = ("a\n".as_bytes(), b"\xFF\xFEa\0\n\0\xE9\0\n\0".as_slice());
    assert_eq!(Trees::new(left, right).selected(None), right);
}

#[test]
fn dropping_every_change_gives_back_the_encoding_before() {
    let left = [BOM, LEFT].concat();
    assert_eq!(Trees::new(&left, RIGHT).selected(Some(DROP_ALL)), left);
}

#[test]
fn a_partial_selection_takes_the_encoding_after_the_change() {
    let right = [BOM, RIGHT].concat();
    let expected = [BOM, b"a\nb\nc\nD\ne\n"].concat();
    assert_eq!(Trees::new(LEFT, &right).selected(Some(DROP_FIRST)), expected);
}

/// `é` is one byte in Windows-1252 and two in UTF-8. A selection of both keeps each line's
/// bytes.
#[test]
fn a_windows_1252_line_keeps_its_byte_beside_utf_8() {
    let (left, right) = (b"\xE9\nb\nc\n".as_slice(), b"\xC3\xA9\nb\nC\n".as_slice());
    assert_eq!(Trees::new(left, right).selected(None), right);
    let trees = Trees::new(left, right);
    let drop_first = r#"{"Pick":{"region":0,"sources":[{"Side":0}]}}"#;
    assert_eq!(trees.selected(Some(drop_first)), b"\xE9\nb\nC\n");
}

#[test]
fn a_last_line_without_a_newline_keeps_its_bytes_either_way() {
    let (left, right) = (b"a\nb".as_slice(), b"a\nb\nc".as_slice());
    assert_eq!(Trees::new(left, right).selected(None), right);
    assert_eq!(Trees::new(left, right).selected(Some(DROP_ALL)), left);
}

#[test]
fn conflict_markers_are_plain_text() {
    let left = b"<<<<<<< x\nl\n=======\nr\n>>>>>>> y\n";
    let right = b"<<<<<<< x\nl2\n=======\nr\n>>>>>>> y\n";
    assert_eq!(Trees::new(left, right).selected(None), right);
}

/// OUTPUT is not there, link or file.
fn assert_absent(trees: &Trees) {
    let error = fs::symlink_metadata(trees.file("output")).expect_err("OUTPUT is absent");
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}

fn exits_with_0(run: &Output) {
    assert_eq!(run.status.code(), Some(0), "{run:?}");
}

/// The trees of a path the change adds.
fn added(right: &[u8]) -> Trees {
    let trees = Trees::new(b"", right);
    fs::remove_file(trees.file("left")).expect("removed");
    trees
}

/// The trees of a path the change deletes. jj makes no directory for it on the right.
fn deleted(left: &[u8]) -> Trees {
    let trees = Trees::new(left, b"");
    for side in ["right", "output"] {
        fs::remove_dir_all(trees.file(side).parent().expect("a directory")).expect("removed");
    }
    trees
}

#[test]
fn an_added_file_is_kept_in_whole_or_in_part_or_left_out() {
    assert_eq!(added(b"a\nb\n").selected(None), b"a\nb\n");
    let cut = r#"{"Edit":[{"range":{"start":0,"end":2},"text":""}]}"#;
    assert_eq!(added(b"a\nb\n").selected(Some(cut)), b"b\n");
    let trees = added(b"a\nb\n");
    exits_with_0(&trees.run(Some(DROP_ALL), ""));
    assert_absent(&trees);
}

#[test]
fn a_deleted_file_stays_deleted_or_comes_back_with_its_directory() {
    let trees = deleted(LEFT);
    exits_with_0(&trees.run(None, ""));
    assert_absent(&trees);
    assert_eq!(deleted(LEFT).selected(Some(DROP_ALL)), LEFT);
}

/// The part of a deleted file that stays is in that file's encoding: right has none.
#[test]
fn a_part_of_a_deleted_file_keeps_its_encoding() {
    let left = b"\xFF\xFEa\0\n\0b\0\n\0";
    let edit = r#"{"Edit":[{"range":{"start":0,"end":0},"text":"b\n"}]}"#;
    assert_eq!(deleted(left).selected(Some(edit)), b"\xFF\xFEb\0\n\0");
}

/// A change that empties a file leaves an empty file, not an absent one.
#[test]
fn an_emptied_file_is_not_a_deleted_one() {
    assert_eq!(Trees::new(LEFT, b"").selected(None), b"");
    assert_eq!(Trees::new(b"", RIGHT).selected(Some(DROP_ALL)), b"");
}

#[test]
fn an_empty_file_is_added_or_deleted_whole() {
    assert_eq!(added(b"").selected(None), b"");
    let trees = added(b"");
    exits_with_0(&trees.run(Some(DROP_FILE), ""));
    assert_absent(&trees);
    let trees = deleted(b"");
    exits_with_0(&trees.run(None, ""));
    assert_absent(&trees);
    assert_eq!(deleted(b"").selected(Some(DROP_FILE)), b"");
}

#[test]
fn a_binary_file_is_kept_or_dropped_whole() {
    let (left, right) = (b"a\0b".as_slice(), b"a\0c\r\n".as_slice());
    assert_eq!(Trees::new(left, right).selected(None), right);
    for drop in [DROP_FILE, DROP_ALL] {
        assert_eq!(Trees::new(left, right).selected(Some(drop)), left);
    }
    // Text on one side alone.
    assert_eq!(Trees::new(LEFT, right).selected(Some(DROP_FILE)), LEFT);
    let trees = added(right);
    exits_with_0(&trees.run(Some(DROP_FILE), ""));
    assert_absent(&trees);
    assert_eq!(deleted(left).selected(Some(DROP_FILE)), left);
}

/// Invalid UTF-8 after a byte order mark: no text, so no choice of lines.
#[test]
fn a_file_that_does_not_decode_is_kept_or_dropped_whole() {
    let right = [BOM, b"\xFF\n"].concat();
    assert_eq!(Trees::new(LEFT, &right).selected(None), right);
    assert_eq!(Trees::new(LEFT, &right).selected(Some(DROP_FILE)), LEFT);
}

#[test]
fn a_file_past_the_size_limit_is_kept_or_dropped_whole() {
    const MIB: usize = 1024 * 1024;
    let right = vec![b'a'; MIB + 1];
    let config = "max-file-size-mib = 1\n";
    let trees = Trees::new(LEFT, &right);
    exits_with_0(&trees.run(Some(DROP_FILE), config));
    assert_eq!(trees.output(), LEFT);
    let trees = Trees::new(LEFT, &right);
    exits_with_0(&trees.run(None, config));
    assert!(trees.output() == right, "OUTPUT is right, byte for byte");
}

/// The text is the same, so no line shows the change.
#[test]
fn a_change_of_encoding_alone_is_kept_or_dropped_whole() {
    let right = [BOM, LEFT].concat();
    assert_eq!(Trees::new(LEFT, &right).selected(None), right);
    assert_eq!(Trees::new(LEFT, &right).selected(Some(DROP_FILE)), LEFT);
}

/// The lines of a whole entry cannot be picked: it has none.
#[test]
fn a_pick_the_path_has_no_change_for_is_refused() {
    let trees = Trees::new(LEFT, RIGHT);
    let message = refused(&trees, trees.run(Some(DROP_FILE), ""));
    assert!(message.contains("line 1 does not apply: "), "{message}");
}

#[test]
fn a_path_neither_side_has_is_an_error_unless_jj_passes_it() {
    let trees = Trees::new(LEFT, RIGHT);
    for side in ["left", "right", "output"] {
        fs::remove_file(trees.file(side)).expect("removed");
    }
    exits_with_0(&trees.run(None, ""));
    assert_absent(&trees);
    let run = Command::new(BINARY)
        .env("TRIAD_LOG_DIR", trees.dir.path().join("logs"))
        .env("TRIAD_CONFIG", trees.dir.path().join("config.triad"))
        .current_dir(trees.dir.path())
        .args(["edit", "--headless", "no-left", "no-right", "out"])
        .output()
        .expect("runs");
    assert_eq!(run.status.code(), Some(ERROR_EXIT), "{run:?}");
    let message = String::from_utf8(run.stderr).expect("UTF-8");
    assert!(message.starts_with(&read_error(Path::new("no-right"))), "{message}");
}

/// jj lists `a.txt` as deleted when a directory takes its name.
#[test]
fn a_directory_in_place_of_a_file_is_an_absent_file() {
    let trees = Trees::new(LEFT, b"");
    for side in ["right", "output"] {
        fs::remove_file(trees.file(side)).expect("removed");
        fs::create_dir(trees.file(side)).expect("made");
        fs::write(trees.file(side).join("b"), "b\n").expect("written");
    }
    exits_with_0(&trees.run(None, ""));
    assert_eq!(fs::read(trees.file("output").join("b")).expect("stays"), b"b\n");
    let run = trees.run(Some(DROP_ALL), "");
    assert_eq!(run.status.code(), Some(ERROR_EXIT), "{run:?}");
    let message = String::from_utf8(run.stderr).expect("UTF-8");
    let path = trees.file("output");
    assert!(
        message.starts_with(&format!("triad-merge: cannot write {}: ", path.display())),
        "{message}"
    );
    assert_eq!(fs::read(path.join("b")).expect("stays"), b"b\n");
}

#[test]
fn a_command_that_does_not_apply_writes_nothing() {
    let trees = Trees::new(LEFT, RIGHT);
    let commands = format!("{DROP_FIRST}\n{}", DROP_FIRST.replace('1', "99"));
    let message = refused(&trees, trees.run(Some(&commands), ""));
    assert!(message.contains("line 2 does not apply: "), "{message}");
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    const EXECUTABLE: u32 = 0o755;
    const PLAIN: u32 = 0o644;
    /// jj makes the files of the left tree read-only.
    const READ_ONLY_EXECUTABLE: u32 = 0o555;
    const EXECUTE_BITS: u32 = 0o111;
    const PERMISSION_BITS: u32 = 0o777;

    fn set_mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("set");
    }

    fn mode(trees: &Trees) -> u32 {
        let metadata = fs::symlink_metadata(trees.file("output")).expect("OUTPUT");
        metadata.permissions().mode() & PERMISSION_BITS
    }

    /// Trees whose files on the right, OUTPUT among them, are executable.
    fn made_executable(left: &[u8], right: &[u8]) -> Trees {
        let trees = Trees::new(left, right);
        for side in ["right", "output"] {
            set_mode(&trees.file(side), EXECUTABLE);
        }
        trees
    }

    #[test]
    fn output_keeps_its_executable_bit() {
        let trees = made_executable(LEFT, RIGHT);
        set_mode(&trees.file("left"), EXECUTABLE);
        trees.selected(Some(DROP_FIRST));
        assert_eq!(mode(&trees), EXECUTABLE);
    }

    #[test]
    fn the_executable_bit_and_the_lines_are_chosen_apart() {
        let trees = made_executable(LEFT, RIGHT);
        assert_eq!(trees.selected(Some(DROP_FILE)), RIGHT);
        assert_eq!(mode(&trees), PLAIN);
        let trees = made_executable(LEFT, RIGHT);
        assert_eq!(trees.selected(Some(DROP_FIRST)), b"a\nb\nc\nD\ne\n");
        assert_eq!(mode(&trees), EXECUTABLE);
        let trees = made_executable(LEFT, RIGHT);
        assert_eq!(trees.selected(Some(DROP_ALL)), LEFT);
        assert_eq!(mode(&trees), PLAIN, "dropping everything drops the bit too");
    }

    #[test]
    fn a_dropped_loss_of_the_bit_gives_it_back() {
        let trees = Trees::new(LEFT, RIGHT);
        set_mode(&trees.file("left"), READ_ONLY_EXECUTABLE);
        trees.selected(Some(DROP_FILE));
        assert_eq!(mode(&trees), EXECUTABLE);
    }

    /// Only those who may read the file may execute it.
    #[test]
    fn a_private_file_stays_private() {
        let trees = Trees::new(LEFT, RIGHT);
        set_mode(&trees.file("left"), EXECUTABLE);
        set_mode(&trees.file("output"), 0o600);
        trees.selected(Some(DROP_FILE));
        assert_eq!(mode(&trees), 0o700);
    }

    #[test]
    fn a_change_of_the_bit_alone_is_kept_or_dropped() {
        let trees = made_executable(LEFT, LEFT);
        assert_eq!(trees.selected(None), LEFT);
        assert_eq!(mode(&trees), EXECUTABLE);
        assert_eq!(trees.selected(Some(DROP_FILE)), LEFT);
        assert_eq!(mode(&trees), PLAIN);
    }

    #[test]
    fn a_deleted_file_comes_back_executable_and_writable() {
        for left in [LEFT, b"a\0b"] {
            let trees = deleted(left);
            set_mode(&trees.file("left"), READ_ONLY_EXECUTABLE);
            assert_eq!(trees.selected(Some(DROP_ALL)), left);
            assert_eq!(mode(&trees) & EXECUTE_BITS, EXECUTE_BITS);
            fs::write(trees.file("output"), b"x").expect("OUTPUT is writable");
        }
    }

    /// Replace `side`'s file with a link to `target`.
    fn link(trees: &Trees, side: &str, target: &str) {
        let path = trees.file(side);
        fs::remove_file(&path).expect("removed");
        symlink(target, path).expect("linked");
    }

    fn link_text(trees: &Trees) -> PathBuf {
        fs::read_link(trees.file("output")).expect("OUTPUT is a link")
    }

    /// The links' targets do not exist, as most do not in jj's sparse trees.
    #[test]
    fn a_changed_link_is_kept_or_dropped_whole() {
        let trees = Trees::new(LEFT, RIGHT);
        link(&trees, "left", "../old");
        link(&trees, "right", "../new");
        link(&trees, "output", "../new");
        exits_with_0(&trees.run(None, ""));
        assert_eq!(link_text(&trees), Path::new("../new"));
        exits_with_0(&trees.run(Some(DROP_FILE), ""));
        assert_eq!(link_text(&trees), Path::new("../old"));
    }

    /// Run the edit with a named pipe as `side`'s file, which gives `bytes` to one reader.
    fn run_piped(
        trees: &Trees,
        side: &str,
        bytes: &[u8],
        commands: Option<&str>,
        config: &str,
    ) -> Output {
        let pipe = trees.file(side);
        fs::remove_file(&pipe).expect("removed");
        assert!(Command::new("mkfifo").arg(&pipe).status().expect("runs").success());
        std::thread::scope(|scope| {
            // triad closes a pipe past the limit early, which fails the write.
            scope.spawn(|| fs::write(&pipe, bytes));
            trees.run(commands, config)
        })
    }

    /// As shell process substitution passes one (spec §4.1). Bytes taken whole are the bytes
    /// read for the comparison: a second read would find none.
    #[test]
    fn a_pipe_is_read_once_and_kept_whole_or_in_part() {
        const BINARY_FILE: &[u8] = b"a\0b";
        for (side, bytes, commands, expected) in [
            ("right", RIGHT, None, RIGHT),
            ("right", RIGHT, Some(DROP_FIRST), b"a\nb\nc\nD\ne\n".as_slice()),
            ("right", BINARY_FILE, None, BINARY_FILE),
            ("right", LEFT, None, LEFT),
            ("left", BINARY_FILE, Some(DROP_FILE), BINARY_FILE),
        ] {
            let trees = Trees::new(LEFT, RIGHT);
            fs::write(trees.file("output"), "mine\n").expect("written");
            exits_with_0(&run_piped(&trees, side, bytes, commands, ""));
            assert_eq!(trees.output(), expected, "{side} {commands:?}");
        }
    }

    /// The paths of an open file, as process substitution passes one, are links on Linux, and
    /// `/dev/stdin` is one on macOS too. The file they lead to is the version, not the link.
    /// On macOS a second read of one goes on where the first ended.
    #[test]
    fn a_path_of_an_open_file_is_that_file() {
        const BINARY_FILE: &[u8] = b"a\0b";
        for right in ["/dev/stdin", "/dev/fd/0"] {
            for (bytes, from_pipe) in
                [(RIGHT, true), (BINARY_FILE, true), (RIGHT, false), (BINARY_FILE, false)]
            {
                let trees = Trees::new(LEFT, RIGHT);
                let source = trees.dir.path().join("source");
                fs::write(&source, bytes).expect("written");
                let output = trees.dir.path().join("out");
                fs::write(&output, "mine\n").expect("written");
                let mut cat = Command::new("cat")
                    .arg(&source)
                    .stdout(std::process::Stdio::piped())
                    .spawn()
                    .expect("runs");
                let pipe = cat.stdout.take().expect("piped");
                let file = fs::File::open(&source).expect("opens");
                let run = Command::new(BINARY)
                    .env("TRIAD_LOG_DIR", trees.dir.path().join("logs"))
                    .env("TRIAD_CONFIG", trees.dir.path().join("config.triad"))
                    .env_remove("TRIAD_LOG")
                    .args(["edit", "--headless"])
                    .args([&trees.file("left"), Path::new(right), &output])
                    .stdin(if from_pipe { pipe.into() } else { std::process::Stdio::from(file) })
                    .output()
                    .expect("runs");
                cat.wait().expect("ends");
                exits_with_0(&run);
                let metadata = fs::symlink_metadata(&output).expect("OUTPUT");
                assert!(metadata.is_file(), "{right}, a pipe: {from_pipe}");
                assert_eq!(fs::read(&output).expect("read"), bytes, "{right}, {from_pipe}");
            }
        }
    }

    /// triad holds no more than the limit, so it cannot keep the pipe's bytes whole.
    #[test]
    fn a_pipe_past_the_limit_is_refused() {
        let trees = Trees::new(LEFT, RIGHT);
        let large = vec![b'x'; (1 << 20) + 1];
        let run = run_piped(&trees, "right", &large, None, "max-file-size-mib = 1\n");
        let message = refused(&trees, run);
        assert!(message.starts_with(&read_error(&trees.file("right"))), "{message}");
        assert!(message.contains("max-file-size-mib"), "{message}");
    }

    /// `file/` names a directory, so it leads nowhere where `file` is a file. `Path` takes the
    /// two as equal.
    #[test]
    fn a_link_that_gained_a_slash_is_a_change() {
        let trees = Trees::new(LEFT, RIGHT);
        link(&trees, "left", "file");
        link(&trees, "right", "file/");
        link(&trees, "output", "file/");
        let target = || link_text(&trees).into_os_string();
        exits_with_0(&trees.run(Some(DROP_FILE), ""));
        assert_eq!(target(), "file");
        exits_with_0(&trees.run(None, ""));
        assert_eq!(target(), "file/");
    }

    /// The file a link names is not OUTPUT: it must stay as it is.
    #[test]
    fn a_file_that_became_a_link_comes_back_and_the_links_target_stays() {
        let trees = Trees::new(LEFT, RIGHT);
        let target = trees.file("output").with_file_name("target");
        fs::write(&target, "target\n").expect("written");
        link(&trees, "right", "target");
        link(&trees, "output", "target");
        assert_eq!(trees.selected(Some(DROP_FILE)), LEFT);
        assert!(!fs::symlink_metadata(trees.file("output")).expect("OUTPUT").is_symlink());
        assert_eq!(fs::read(target).expect("target"), b"target\n");
    }

    #[test]
    fn a_link_that_became_a_file_comes_back() {
        let trees = Trees::new(LEFT, RIGHT);
        link(&trees, "left", "target");
        assert_eq!(trees.selected(None), RIGHT);
        exits_with_0(&trees.run(Some(DROP_FILE), ""));
        assert_eq!(link_text(&trees), Path::new("target"));
    }

    /// The commit put a link to a directory outside the trees in place of the directory `src`.
    /// Returns the file `a.txt` in that outside directory.
    fn directory_to_link(trees: &Trees) -> PathBuf {
        let outside = trees.dir.path().join("outside");
        fs::create_dir(&outside).expect("made");
        let file = outside.join("a.txt");
        fs::write(&file, "mine\n").expect("written");
        for side in ["right", "output"] {
            let path = trees.file(side);
            let dir = path.parent().expect("a directory");
            fs::remove_dir_all(dir).expect("removed");
            symlink(&outside, dir).expect("linked");
        }
        file
    }

    /// jj passes `src/a.txt` as deleted: what the link leads to is no part of the change.
    #[test]
    fn a_file_behind_a_link_that_replaced_its_directory_is_deleted() {
        let trees = Trees::new(LEFT, RIGHT);
        let outside = directory_to_link(&trees);
        exits_with_0(&trees.run(None, ""));
        assert_eq!(fs::read(&outside).expect("still there"), b"mine\n");
    }

    #[test]
    fn a_file_does_not_come_back_through_a_link() {
        let trees = Trees::new(LEFT, RIGHT);
        let outside = directory_to_link(&trees);
        let run = trees.run(Some(DROP_ALL), "");
        assert_eq!(run.status.code(), Some(ERROR_EXIT), "{run:?}");
        let dir = trees.file("output").parent().expect("a directory").to_owned();
        assert_eq!(
            String::from_utf8(run.stderr).expect("UTF-8"),
            format!(
                "triad-merge: cannot write {}: {} is a link\n",
                trees.file("output").display(),
                dir.display()
            )
        );
        assert_eq!(fs::read(&outside).expect("still there"), b"mine\n");
    }

    #[test]
    fn an_added_link_is_left_out_when_dropped() {
        let trees = added(b"");
        link(&trees, "right", "target");
        link(&trees, "output", "target");
        exits_with_0(&trees.run(Some(DROP_FILE), ""));
        assert_absent(&trees);
    }
}
