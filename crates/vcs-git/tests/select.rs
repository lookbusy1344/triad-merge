//! The versions `stage`, `unstage` and `discard` choose between, and the index a selection
//! leaves (spec §7.6).

use camino::{Utf8Path, Utf8PathBuf};
use gix::index::entry::{Flags, Mode, Stage, Stat};
use vcs::testing::Entry;
use vcs_git::select::{Action, Pick, SelectError, Skipped, Version, Versions};
use vcs_git::testing::Fixture;

const OLD: &[u8] = b"a\nb\nc\n";
const NEW: &[u8] = b"a\nB\nc\n";
const BEFORE: usize = 0;
const AFTER: usize = 1;

fn file(bytes: &[u8]) -> Version {
    Version::File { bytes: bytes.to_vec(), executable: false }
}

/// Each path `action` lists under `within`, with its versions.
fn listed(fixture: &Fixture, action: Action, within: &[&str]) -> Vec<(String, Versions)> {
    let within: Vec<Utf8PathBuf> = within.iter().map(Utf8PathBuf::from).collect();
    let repo = fixture.open();
    let changes = repo.selectable(action, &within).expect("listed");
    let versions = |path: &Utf8PathBuf| changes.versions(path).expect("read");
    changes.paths().iter().map(|path| (path.to_string(), versions(path))).collect()
}

fn names(fixture: &Fixture, action: Action, within: &[&str]) -> Vec<String> {
    listed(fixture, action, within).into_iter().map(|(path, _)| path).collect()
}

fn both(path: &str, before: Version, after: Version) -> (String, Versions) {
    (path.to_owned(), Versions::Both([before, after]))
}

fn bytes(text: &[u8], side: usize) -> Pick {
    Pick::File { bytes: text.to_vec(), side }
}

/// Each stage-0 entry of the index: its path, mode and blob.
fn index(fixture: &Fixture) -> Vec<(String, Mode, Vec<u8>)> {
    let repo = gix::open(fixture.root()).expect("the repository opens");
    let index = repo.open_index().expect("the index is read");
    let held = |entry: &gix::index::Entry| {
        assert_eq!(entry.stage(), Stage::Unconflicted);
        let blob = repo.find_object(entry.id).expect("the blob").detach().data;
        (entry.path(&index).to_string(), entry.mode, blob)
    };
    index.entries().iter().map(held).collect()
}

fn entry(path: &str, bytes: &[u8]) -> (String, Mode, Vec<u8>) {
    (path.to_owned(), Mode::FILE, bytes.to_vec())
}

/// Save `picks` as `action` does on every path it lists under `within`.
fn save(
    fixture: &Fixture,
    action: Action,
    within: &[&str],
    picks: &[(&str, Pick)],
) -> Result<(), SelectError> {
    let within: Vec<Utf8PathBuf> = within.iter().map(Utf8PathBuf::from).collect();
    let repo = fixture.open();
    let saver = repo.selectable(action, &within).expect("listed").index_save().expect("read");
    saver.save(picks.iter().map(|(path, pick)| Ok(((*path).into(), pick.clone()))))
}

/// `a.txt` changed on disk and staged, `b.txt` changed on disk only, `c.txt` unchanged.
fn changed() -> Fixture {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", OLD), ("b.txt", OLD), ("c.txt", OLD)]);
    fixture.stage(&[("a.txt", b"staged\n"), ("b.txt", OLD), ("c.txt", OLD)]);
    fixture.write("a.txt", NEW);
    fixture.write("b.txt", NEW);
    fixture.write("c.txt", OLD);
    fixture
}

#[test]
fn each_action_chooses_between_two_of_gits_three_versions() {
    let fixture = changed();
    let on_disk =
        [both("a.txt", file(b"staged\n"), file(NEW)), both("b.txt", file(OLD), file(NEW))];
    assert_eq!(listed(&fixture, Action::Stage, &[]), on_disk);
    assert_eq!(listed(&fixture, Action::Discard, &[]), on_disk);
    assert_eq!(
        listed(&fixture, Action::Unstage, &[]),
        [both("a.txt", file(OLD), file(b"staged\n"))]
    );
}

#[test]
fn paths_narrow_the_list_by_whole_names() {
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("dir/a", OLD), ("dir/b", OLD), ("dirt", OLD)];
    fixture.commit("one", files);
    fixture.stage(files);
    for (path, _) in files {
        fixture.write(path, NEW);
    }
    assert_eq!(names(&fixture, Action::Stage, &["dir"]), ["dir/a", "dir/b"]);
    assert_eq!(names(&fixture, Action::Stage, &["dir/b", "dirt"]), ["dir/b", "dirt"]);
    assert_eq!(names(&fixture, Action::Stage, &[""]), ["dir/a", "dir/b", "dirt"]);
}

#[test]
fn only_stage_lists_an_untracked_file_and_only_under_a_path_given() {
    let fixture = changed();
    fixture.write("new/n.txt", b"n\n");
    fixture.write("new/skip.log", b"log\n");
    fixture.write(".gitignore", b"*.log\n");
    assert_eq!(names(&fixture, Action::Stage, &[]), ["a.txt", "b.txt"]);
    assert_eq!(
        listed(&fixture, Action::Stage, &["new"]),
        [both("new/n.txt", Version::Absent, file(b"n\n"))]
    );
    assert_eq!(names(&fixture, Action::Discard, &["new"]), [""; 0]);
    assert_eq!(names(&fixture, Action::Unstage, &["new"]), [""; 0]);
}

#[test]
fn a_repository_without_a_commit_or_an_index_stages_its_first_file() {
    let fixture = Fixture::new();
    fixture.write("a.txt", NEW);
    assert_eq!(names(&fixture, Action::Unstage, &[]), [""; 0]);
    save(&fixture, Action::Stage, &["a.txt"], &[("a.txt", bytes(NEW, AFTER))]).expect("saved");
    assert_eq!(index(&fixture), [entry("a.txt", NEW)]);
    assert_eq!(listed(&fixture, Action::Unstage, &[]), [both("a.txt", Version::Absent, file(NEW))]);
}

#[test]
fn a_selection_writes_only_the_index_entries_it_changes() {
    let fixture = changed();
    save(
        &fixture,
        Action::Stage,
        &[],
        &[("a.txt", bytes(b"staged\n", BEFORE)), ("b.txt", bytes(b"part\n", AFTER))],
    )
    .expect("saved");
    assert_eq!(
        index(&fixture),
        [entry("a.txt", b"staged\n"), entry("b.txt", b"part\n"), entry("c.txt", OLD)]
    );
    let on_disk = std::fs::read(fixture.root().join("b.txt")).expect("read");
    assert_eq!(on_disk, NEW, "the working tree is not touched");
}

#[test]
fn an_absent_pick_takes_the_entry_out() {
    let fixture = changed();
    save(&fixture, Action::Stage, &[], &[("b.txt", Pick::Absent)]).expect("saved");
    assert_eq!(index(&fixture), [entry("a.txt", b"staged\n"), entry("c.txt", OLD)]);
}

#[test]
fn a_deleted_file_has_no_version_after() {
    let fixture = changed();
    std::fs::remove_file(fixture.root().join("b.txt")).expect("removed");
    assert_eq!(
        listed(&fixture, Action::Stage, &["b.txt"]),
        [both("b.txt", file(OLD), Version::Absent)]
    );
}

#[test]
fn the_mode_comes_from_the_side_picked() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", OLD)]);
    fixture.stage_entries(&[("a.txt", Entry::Executable(OLD))]);
    let executable = Version::File { bytes: OLD.to_vec(), executable: true };
    assert_eq!(listed(&fixture, Action::Unstage, &[]), [both("a.txt", file(OLD), executable)]);
    save(&fixture, Action::Unstage, &[], &[("a.txt", bytes(OLD, BEFORE))]).expect("saved");
    assert_eq!(index(&fixture), [entry("a.txt", OLD)]);
}

/// git's index holds no path both as a file and as a directory, so a staged file where a
/// directory of the path given is comes with it.
#[test]
fn a_path_lists_the_staged_file_in_the_place_of_its_directory() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a/b", OLD), ("a/c", OLD), ("d", OLD)]);
    fixture.stage(&[("a", NEW), ("d/e", NEW), ("d/f", NEW)]);
    let added = |path| both(path, Version::Absent, file(NEW));
    let deleted = |path| both(path, file(OLD), Version::Absent);
    assert_eq!(listed(&fixture, Action::Unstage, &["a/b"]), [added("a"), deleted("a/b")]);
    assert_eq!(
        listed(&fixture, Action::Unstage, &["d/e"]),
        [added("d/e")],
        "the index does not hold d"
    );

    let fixture = Fixture::new();
    fixture.commit("one", &[("a", OLD)]);
    fixture.stage(&[("a", OLD)]);
    fixture.write("a/b", NEW);
    fixture.write("a/c", NEW);
    assert_eq!(
        listed(&fixture, Action::Stage, &["a/b"]),
        [deleted("a"), added("a/b")],
        "a/c is untracked and not asked for"
    );
}

#[test]
fn a_save_that_makes_a_path_a_file_and_a_directory_is_refused_whole() {
    let staged: [&[(&str, &[u8])]; 2] = [&[("a", NEW)], &[("a/b", NEW)]];
    let commits: [&[(&str, &[u8])]; 2] = [&[("a/b", OLD)], &[("a", OLD)]];
    for ((staged, committed), back) in staged.into_iter().zip(commits).zip(["a/b", "a"]) {
        let fixture = Fixture::new();
        fixture.commit("one", committed);
        fixture.stage(staged);
        let error = save(&fixture, Action::Unstage, &[], &[(back, bytes(OLD, BEFORE))])
            .expect_err("refused");
        assert!(
            matches!(&error, SelectError::Overlap { file, below } if file == "a" && below == "a/b"),
            "{error}"
        );
        assert_eq!(index(&fixture), [entry(staged[0].0, NEW)]);
    }
}

/// `a-b` sorts between `a` and `a/b` in the index.
#[test]
fn a_file_takes_the_place_of_a_directory() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a/b", OLD), ("a-b", OLD)]);
    fixture.stage(&[("a", NEW), ("a-b", OLD)]);
    let picks = [("a", Pick::Absent), ("a/b", bytes(OLD, BEFORE))];
    save(&fixture, Action::Unstage, &[], &picks).expect("saved");
    assert_eq!(index(&fixture), [entry("a-b", OLD), entry("a/b", OLD)]);
}

/// An index that moved on since the list is left whole: no entry of the save is written.
#[test]
fn an_index_changed_since_the_list_is_refused_whole() {
    let fixture = changed();
    let repo = fixture.open();
    let saver = repo.selectable(Action::Stage, &[]).expect("listed").index_save().expect("read");
    fixture.stage(&[("a.txt", b"staged\n"), ("b.txt", b"other\n"), ("c.txt", OLD)]);
    let picks = [("a.txt".into(), bytes(NEW, AFTER)), ("b.txt".into(), bytes(NEW, AFTER))];
    let error = saver.save(picks.map(Ok::<_, SelectError>)).expect_err("refused");
    assert!(matches!(&error, SelectError::Changed(path) if path == "b.txt"), "{error}");
    assert_eq!(
        index(&fixture),
        [entry("a.txt", b"staged\n"), entry("b.txt", b"other\n"), entry("c.txt", OLD)]
    );
}

/// A commit of what is staged makes the index the same as `HEAD`: dropping the change then
/// would stage its reverse.
#[test]
fn an_unstage_after_a_commit_of_the_path_is_refused_whole() {
    let fixture = changed();
    let staged: &[(&str, &[u8])] = &[("a.txt", b"staged\n"), ("b.txt", NEW), ("c.txt", OLD)];
    fixture.stage(staged);
    let repo = fixture.open();
    let saver = repo.selectable(Action::Unstage, &[]).expect("listed").index_save().expect("read");
    let pick = |path: &str| Ok::<_, SelectError>((path.into(), bytes(OLD, BEFORE)));
    fixture.commit("two", &[("a.txt", OLD), ("b.txt", NEW), ("c.txt", OLD)]);
    let error = saver.save([pick("a.txt"), pick("b.txt")]).expect_err("refused");
    assert!(matches!(&error, SelectError::HeadChanged(path) if path == "b.txt"), "{error}");
    let before = staged.iter().map(|(path, bytes)| entry(path, bytes)).collect::<Vec<_>>();
    assert_eq!(index(&fixture), before);
    saver.save([pick("a.txt")]).expect("the commit left a.txt as it was");
    assert_eq!(index(&fixture)[0], entry("a.txt", OLD));
}

#[test]
fn a_stage_goes_on_after_a_commit() {
    let fixture = changed();
    let repo = fixture.open();
    let saver = repo.selectable(Action::Stage, &[]).expect("listed").index_save().expect("read");
    fixture.commit("two", &[("a.txt", b"staged\n"), ("b.txt", NEW), ("c.txt", OLD)]);
    saver.save([Ok::<_, SelectError>(("b.txt".into(), bytes(NEW, AFTER)))]).expect("saved");
    assert_eq!(index(&fixture)[1], entry("b.txt", NEW));
}

#[test]
fn a_second_save_goes_on_from_the_first() {
    let fixture = changed();
    let repo = fixture.open();
    let saver = repo.selectable(Action::Stage, &[]).expect("listed").index_save().expect("read");
    for text in [NEW, b"again\n"] {
        saver.save([Ok::<_, SelectError>(("b.txt".into(), bytes(text, AFTER)))]).expect("saved");
        assert_eq!(index(&fixture)[1], entry("b.txt", text));
    }
}

#[test]
fn a_locked_index_is_an_error_and_stays_as_it_was() {
    let fixture = changed();
    let before = index(&fixture);
    let lock = fixture.root().join(".git/index.lock");
    std::fs::write(&lock, "").expect("locked");
    save(&fixture, Action::Stage, &[], &[("b.txt", bytes(NEW, AFTER))]).expect_err("locked");
    assert_eq!(index(&fixture), before);
    assert!(lock.exists(), "another program's lock stays");
}

#[test]
fn a_conflict_and_a_submodule_are_skipped_by_name() {
    let fixture = Fixture::new();
    fixture.commit_entries("one", &[("sub", Entry::Submodule)]);
    fixture.stage_entries(&[("sub", Entry::SubmoduleMoved)]);
    assert_eq!(
        listed(&fixture, Action::Unstage, &[]),
        [("sub".to_owned(), Versions::Skipped(Skipped::Submodule))]
    );
    let sides = [OLD, b"l\n", b"r\n"].map(|bytes| Some(Entry::File(bytes)));
    fixture.stage_conflicts(&[], &[("a.txt", sides)]);
    fixture.write("a.txt", b"<<<<<<<\n");
    assert_eq!(
        listed(&fixture, Action::Unstage, &["a.txt"]),
        [("a.txt".to_owned(), Versions::Skipped(Skipped::Conflict))]
    );
    for action in [Action::Stage, Action::Discard] {
        assert_eq!(
            listed(&fixture, action, &[]),
            [("a.txt".to_owned(), Versions::Skipped(Skipped::Conflict))],
            "{action:?}"
        );
    }
}

/// git's status shows such a submodule as modified; each command names it as skipped.
#[test]
fn a_submodule_checked_out_at_another_commit_is_skipped_by_name() {
    let fixture = Fixture::new();
    let inner = Fixture::new_in(fixture.root());
    let recorded = inner.commit("one", &[("i.txt", b"1\n")]);
    inner.commit("two", &[("i.txt", b"2\n")]);
    let name = inner.root().file_name().expect("a directory name").to_owned();
    let gitmodules = format!("[submodule \"{name}\"]\n\tpath = {name}\n\turl = ./{name}\n");
    fixture.track_submodule(&[(".gitmodules", gitmodules.as_bytes())], &name, recorded);
    fixture.write(".gitmodules", gitmodules.as_bytes());
    for action in [Action::Stage, Action::Discard] {
        assert_eq!(
            listed(&fixture, action, &[]),
            [(name.clone(), Versions::Skipped(Skipped::Submodule))],
            "{action:?}"
        );
    }
}

#[test]
fn a_file_past_the_limit_is_skipped_and_the_rest_listed() {
    let fixture = changed();
    fixture.write("b.txt", &vec![b'x'; (1 << 20) + 1]);
    let limit = merge_content::ByteLimit::from_mib(1).expect("a limit");
    let repo = fixture.open().with_limit(limit);
    let changes = repo.selectable(Action::Stage, &[]).expect("listed");
    let versions = |path: &str| changes.versions(Utf8Path::new(path)).expect("read");
    assert_eq!(versions("a.txt"), Versions::Both([file(b"staged\n"), file(NEW)]));
    assert_eq!(versions("b.txt"), Versions::Skipped(Skipped::TooLarge));
}

/// The index holds git's form of a file and the working tree its own, so each command shows
/// the form it writes.
#[test]
fn line_endings_take_the_form_of_where_the_selection_goes() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", OLD)]);
    fixture.stage(&[("a.txt", OLD)]);
    fixture.append_config("[core]\n\tautocrlf = true\n");
    fixture.write("a.txt", b"a\r\nB\r\nc\r\n");
    assert_eq!(listed(&fixture, Action::Stage, &[]), [both("a.txt", file(OLD), file(NEW))]);
    assert_eq!(
        listed(&fixture, Action::Discard, &[]),
        [both("a.txt", file(b"a\r\nb\r\nc\r\n"), file(b"a\r\nB\r\nc\r\n"))]
    );
}

/// `git add -N` records a name without content.
#[test]
fn an_intent_to_add_counts_as_no_file_until_it_is_staged() {
    let fixture = Fixture::new();
    fixture.commit("one", &[("a.txt", OLD)]);
    fixture.stage(&[("a.txt", OLD), ("n.txt", b"")]);
    let repo = gix::open(fixture.root()).expect("opens");
    let mut file_index = repo.open_index().expect("read");
    let noted = file_index
        .entry_mut_by_path_and_stage("n.txt".into(), Stage::Unconflicted)
        .expect("the entry");
    noted.flags |= Flags::INTENT_TO_ADD | Flags::EXTENDED;
    file_index.write(gix::index::write::Options::default()).expect("written");
    fixture.write("a.txt", OLD);
    fixture.write("n.txt", NEW);
    assert_eq!(listed(&fixture, Action::Stage, &[]), [both("n.txt", Version::Absent, file(NEW))]);
    assert_eq!(names(&fixture, Action::Discard, &[]), [""; 0]);
    assert_eq!(names(&fixture, Action::Unstage, &[]), [""; 0]);
    save(&fixture, Action::Stage, &[], &[("n.txt", bytes(b"part\n", AFTER))]).expect("saved");
    assert_eq!(index(&fixture)[1], entry("n.txt", b"part\n"));
    let staged = gix::open(fixture.root()).expect("opens").open_index().expect("read");
    let staged = staged.entry_by_path("n.txt".into()).expect("the entry");
    assert!(!staged.flags.contains(Flags::INTENT_TO_ADD));
    assert_eq!(staged.stat, Stat::default(), "git compares the file again");
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    use super::*;

    fn make_executable(fixture: &Fixture, path: &str) {
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(fixture.root().join(path), mode).expect("set");
    }

    #[test]
    fn the_executable_bit_counts_unless_git_ignores_it() {
        let fixture = changed();
        make_executable(&fixture, "b.txt");
        let after = |executable| Version::File { bytes: NEW.to_vec(), executable };
        for action in [Action::Stage, Action::Discard] {
            assert_eq!(
                listed(&fixture, action, &["b.txt"]),
                [both("b.txt", file(OLD), after(true))]
            );
        }
        fixture.append_config("[core]\n\tfileMode = false\n");
        assert_eq!(
            listed(&fixture, Action::Stage, &["b.txt"]),
            [both("b.txt", file(OLD), after(false))]
        );
        let executable = Version::File { bytes: OLD.to_vec(), executable: true };
        assert_eq!(
            listed(&fixture, Action::Discard, &["b.txt"]),
            [both("b.txt", executable, after(true))],
            "a discard leaves the bit on disk"
        );
    }

    #[test]
    fn a_link_is_its_target_and_hides_what_is_behind_it() {
        let fixture = Fixture::new();
        let files: &[(&str, &[u8])] = &[("a.txt", OLD), ("dir/b.txt", OLD)];
        fixture.commit("one", files);
        fixture.stage(files);
        fixture.write("other/b.txt", OLD);
        symlink("gone", fixture.root().join("a.txt")).expect("linked");
        symlink("other", fixture.root().join("dir")).expect("linked");
        assert_eq!(
            listed(&fixture, Action::Stage, &["a.txt", "dir/b.txt"]),
            [
                both("a.txt", file(OLD), Version::Link("gone".into())),
                both("dir/b.txt", file(OLD), Version::Absent),
            ]
        );
        save(&fixture, Action::Stage, &["a.txt"], &[("a.txt", Pick::Link("gone".into()))])
            .expect("saved");
        assert_eq!(index(&fixture)[0], ("a.txt".to_owned(), Mode::SYMLINK, b"gone".to_vec()));
    }
}

/// A filter that fails, on a file not asked for, is none of the command's.
#[test]
fn a_path_given_runs_no_filter_of_another_file() {
    let fixture = changed();
    fixture.append_config("[filter \"broken\"]\n\tclean = false\n\trequired = true\n");
    fixture.write(".gitattributes", b"a.txt filter=broken\n");
    for action in [Action::Stage, Action::Discard] {
        assert_eq!(
            listed(&fixture, action, &["b.txt"]),
            [both("b.txt", file(OLD), file(NEW))],
            "{action:?}"
        );
    }
    let repo = fixture.open();
    assert!(repo.selectable(Action::Stage, &["a.txt".into()]).is_err(), "the filter does fail");
}

#[test]
fn a_file_past_the_limit_runs_no_filter() {
    use merge_content::ByteLimit;

    let fixture = changed();
    fixture.append_config("[filter \"broken\"]\n\tclean = false\n\trequired = true\n");
    fixture.write(".gitattributes", b"a.txt filter=broken\n");
    let limit = ByteLimit::from_mib(1).expect("a small limit");
    fixture.write("a.txt", &vec![b'x'; usize::try_from(limit.probe()).expect("one MiB")]);
    let repo = fixture.open().with_limit(limit);
    for action in [Action::Stage, Action::Discard] {
        let changes = repo.selectable(action, &["a.txt".into()]).expect("listed");
        assert_eq!(changes.paths(), [Utf8Path::new("a.txt")]);
        assert_eq!(
            changes.versions(Utf8Path::new("a.txt")).expect("read"),
            Versions::Skipped(Skipped::TooLarge)
        );
    }
}

/// A copied or touched file has another time than the index recorded, and the same bytes.
#[test]
fn an_unchanged_file_past_the_limit_is_not_listed() {
    let fixture = Fixture::new();
    let limit = merge_content::ByteLimit::from_mib(1).expect("a limit");
    let large = vec![b'x'; usize::try_from(limit.probe()).expect("one MiB")];
    fixture.stage(&[("a.txt", &large)]);
    let file = fixture.write("a.txt", &large);
    let mut index = gix::open(fixture.root()).expect("opens").open_index().expect("an index");
    let metadata = gix::index::fs::Metadata::from_path_no_follow(file.as_std_path()).expect("read");
    let mut stat = gix::index::entry::Stat::from_fs(&metadata).expect("a stat");
    stat.mtime.secs -= 60;
    index.entries_mut()[0].stat = stat;
    index.write(gix::index::write::Options::default()).expect("written");

    let repo = fixture.open().with_limit(limit);
    for action in [Action::Stage, Action::Discard] {
        assert!(repo.selectable(action, &[]).expect("listed").paths().is_empty(), "{action:?}");
    }
    fixture.write("a.txt", &vec![b'y'; large.len()]);
    for action in [Action::Stage, Action::Discard] {
        let changes = repo.selectable(action, &[]).expect("listed");
        assert_eq!(changes.paths(), [Utf8Path::new("a.txt")], "{action:?}");
    }
}

/// A path is a name, whatever it means in a git pathspec: the filter of a file it would match
/// as a pattern does not run.
#[test]
fn a_path_given_is_no_pattern() {
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("[ab].txt", OLD), ("a.txt", OLD)];
    fixture.commit("one", files);
    fixture.stage(files);
    fixture.write("[ab].txt", NEW);
    fixture.write("a.txt", NEW);
    fixture.append_config("[filter \"broken\"]\n\tclean = false\n\trequired = true\n");
    fixture.write(".gitattributes", b"/a.txt filter=broken\n");
    assert_eq!(names(&fixture, Action::Stage, &["[ab].txt"]), ["[ab].txt"]);
}

#[test]
fn a_path_given_lists_a_file_of_a_directory_that_is_gone() {
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("dir/a", OLD), ("dir/b", OLD)];
    fixture.commit("one", files);
    fixture.stage(files);
    for within in ["dir/a", "dir"] {
        let expected: &[&str] = if within == "dir" { &["dir/a", "dir/b"] } else { &["dir/a"] };
        assert_eq!(names(&fixture, Action::Stage, &[within]), expected);
        assert_eq!(names(&fixture, Action::Discard, &[within]), expected);
    }
}

/// git stages a repository in the place of a file as a submodule, never as a deletion.
#[test]
fn a_file_replaced_by_a_repository_is_skipped_by_name() {
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("dir", OLD), ("nested", OLD)];
    fixture.commit("one", files);
    fixture.stage(files);
    gix::init(fixture.root().join("nested")).expect("git init");
    std::fs::create_dir(fixture.root().join("dir")).expect("made");
    for action in [Action::Stage, Action::Discard] {
        assert_eq!(
            listed(&fixture, action, &[]),
            [
                both("dir", file(OLD), Version::Absent),
                ("nested".to_owned(), Versions::Skipped(Skipped::Submodule)),
            ],
            "{action:?}"
        );
    }
}

#[test]
fn a_sparse_index_is_refused_for_each_action() {
    let fixture = Fixture::new();
    fixture.commit("base", &[("a.txt", OLD), ("out/x.txt", OLD)]);
    fixture.stage(&[("a.txt", OLD), ("out/x.txt", OLD)]);
    fixture.write("a.txt", NEW);
    fixture.make_sparse("out");
    for action in [Action::Stage, Action::Unstage, Action::Discard] {
        match fixture.open().selectable(action, &[]) {
            Err(vcs::VcsError::Backend { source, .. }) => assert_eq!(
                source.to_string(),
                "triad cannot read a sparse index; run git sparse-checkout reapply --no-sparse-index"
            ),
            Err(other) => panic!("a sparse-index refusal, got {other}"),
            Ok(_) => panic!("a sparse-index refusal for {action:?}"),
        }
    }
}

/// git trusts the size and times of an entry once the index is newer than the file. A save
/// writes a newer index, so it marks the entry of `edited.txt` for a comparison. An entry
/// whose file has its content stays as it is, so `git diff-files` does not name it.
#[test]
fn a_save_keeps_an_edit_made_in_the_second_of_the_index_in_view() {
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("a.txt", OLD), ("edited.txt", OLD), ("same.txt", OLD)];
    fixture.commit("one", files);
    fixture.stage_then_edit_in_one_second(files, &[("a.txt", NEW), ("edited.txt", NEW)]);
    assert_eq!(names(&fixture, Action::Stage, &[]), ["a.txt", "edited.txt"]);
    save(&fixture, Action::Stage, &["a.txt"], &[("a.txt", bytes(NEW, AFTER))]).expect("saved");
    assert_eq!(names(&fixture, Action::Stage, &[]), ["edited.txt"]);
    let repo = gix::open(fixture.root()).expect("the repository opens");
    let index = repo.open_index().expect("the index is read");
    let size = |path: &str| index.entry_by_path(path.into()).expect("the entry").stat.size;
    assert_eq!((size("edited.txt"), size("same.txt")), (0, 6));
}

/// The file holds the bytes of the blob, but `git add` would store them with `\n`, so git
/// lists it as changed.
#[test]
fn a_save_keeps_in_view_a_file_that_a_filter_makes_different_from_its_entry() {
    const CRLF: &[u8] = b"a\r\n";
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] =
        &[(".gitattributes", b"filtered.txt text\n"), ("a.txt", OLD), ("filtered.txt", CRLF)];
    fixture.commit("one", files);
    fixture.stage_then_edit_in_one_second(files, &[("a.txt", NEW)]);
    assert_eq!(names(&fixture, Action::Stage, &[]), ["a.txt", "filtered.txt"]);
    save(&fixture, Action::Stage, &["a.txt"], &[("a.txt", bytes(NEW, AFTER))]).expect("saved");
    assert_eq!(names(&fixture, Action::Stage, &[]), ["filtered.txt"]);
}
