//! `stack` and `write_conflict` on jj: conflicts in commits other than the working copy's,
//! listed children first and resolved in place (spec §7.5.1).

use camino::Utf8Path;
use vcs::{IdKind, Repository as _, VcsError};
use vcs_jj::config::ConfigEnv;
use vcs_jj::testing::{Committed, Fixture, Held};
use vcs_jj::{CommitEffect, JjRepository, Origin, StackPath};

const BASE: &[u8] = b"a\n";
const LEFT: &[u8] = b"left\n";
const RIGHT: &[u8] = b"right\n";
const MERGED: &[u8] = b"merged\n";
/// jj's shortest conflict markers.
const MARKER_LENGTH: usize = 7;
/// git's diff3 markers for the conflict of `LEFT` and `RIGHT` over `BASE`, as triad saves
/// an unresolved conflict.
const MARKERS: &[u8] = b"<<<<<<< side 1\nleft\n||||||| base\na\n=======\nright\n>>>>>>> side 2\n";

/// A stack: `merge` of `left` and `right` conflicts in `a.txt`; `child` adds `b.txt` on it,
/// and the working copy sits on `child`, checked out to disk.
struct Stack {
    fixture: Fixture,
    base: Committed,
    left: Committed,
    right: Committed,
    merge: Committed,
    child: Committed,
}

fn stack(fixture: Fixture) -> Stack {
    let base = fixture.commit_on(&[], "base", &[("a.txt", BASE)]);
    let left = fixture.commit_on(&[&base], "left", &[("a.txt", LEFT)]);
    let right = fixture.commit_on(&[&base], "right", &[("a.txt", RIGHT)]);
    let merge = fixture.commit_merged(&[&left, &right], "merge", &[]);
    let child = fixture.commit_merged(&[&merge], "child", &[("b.txt", b"b\n")]);
    fixture.check_out(&[&child]);
    fixture.check_out_to_disk();
    Stack { fixture, base, left, right, merge, child }
}

fn both_stores() -> [(Stack, &'static str); 2] {
    [(stack(Fixture::colocated()), "colocated"), (stack(Fixture::internal()), "internal")]
}

/// The repository with jj's defaults and no user config.
fn open(fixture: &Fixture) -> JjRepository {
    fixture.open().with_config(ConfigEnv::default())
}

fn id(commit: &Committed) -> vcs::CommitId {
    vcs::CommitId::new(commit.commit.clone())
}

/// The path `name` whose conflict arises in its own commit.
fn own(name: &str) -> StackPath {
    StackPath { path: name.into(), origin: Origin::Here, arises: None, untouched: false }
}

/// `a.txt` with a conflict that arises in `from`, named by its change ID.
fn inherited(from: &Committed, origin: Origin, untouched: bool) -> StackPath {
    let arises = Some(from.change_id[..vcs_jj::SHORT_ID].to_owned());
    StackPath { path: a_txt().to_owned(), origin, arises, untouched }
}

fn a_txt() -> &'static Utf8Path {
    Utf8Path::new("a.txt")
}

/// Each descendant's change ID with its conflicted paths before and after.
fn effects(descendants: &[CommitEffect]) -> Vec<(String, Vec<String>, Vec<String>)> {
    let names = |paths: &[camino::Utf8PathBuf]| paths.iter().map(ToString::to_string).collect();
    descendants
        .iter()
        .map(|d| (d.change.id(IdKind::Change).to_owned(), names(&d.before), names(&d.after)))
        .collect()
}

fn short(change_id: &str, effect: &str) -> bool {
    change_id.starts_with(effect)
}

/// The one visible commit described `description`.
fn described(fixture: &Fixture, description: &str) -> Committed {
    let found: Vec<Committed> = fixture
        .visible_commits()
        .into_iter()
        .filter(|visible| visible.description == description)
        .map(|visible| visible.commit)
        .collect();
    match <[Committed; 1]>::try_from(found) {
        Ok([commit]) => commit,
        Err(found) => panic!("{} commits described {description}", found.len()),
    }
}

#[test]
fn the_stack_lists_conflicted_commits_newest_first_marking_inherited_paths() {
    for (Stack { fixture, merge, child, .. }, store) in both_stores() {
        let wc = fixture.working_copy_commit();
        for revset in [Some("conflicts()"), None] {
            let listed = open(&fixture).stack(revset).expect("the stack is listed");
            let ids: Vec<&str> = listed.iter().map(|c| c.id.as_str()).collect();
            assert_eq!(ids, [&wc.commit, &child.commit, &merge.commit], "{store} {revset:?}");
            let from_merge = inherited(&merge, Origin::Listed(id(&merge)), true);
            assert_eq!(listed[0].paths, std::slice::from_ref(&from_merge), "{store}");
            assert_eq!(listed[1].paths, [from_merge], "{store}");
            assert_eq!(listed[2].paths, [own("a.txt")], "{store}");
            assert_eq!(listed[1].change.summary.as_deref(), Some("child"), "{store}");
            let working_copy: Vec<bool> = listed.iter().map(|c| c.working_copy).collect();
            assert_eq!(working_copy, [true, false, false], "{store}: only @ is the working copy");
        }
    }
}

#[test]
fn a_conflict_that_arises_outside_the_listed_commits_is_unlisted() {
    for (Stack { fixture, merge, child, .. }, store) in both_stores() {
        let wc = fixture.working_copy_commit();
        let revset = format!("{}::", child.commit);
        let listed = open(&fixture).stack(Some(&revset)).expect("the stack is listed");
        let ids: Vec<&str> = listed.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, [&wc.commit, &child.commit], "{store}");
        assert_eq!(listed[0].paths, [inherited(&merge, Origin::Unlisted, true)], "{store}");
        assert_eq!(listed[1].paths, [inherited(&merge, Origin::Unlisted, true)], "{store}");
    }
}

#[test]
fn a_commit_that_changes_an_inherited_conflict_leaves_it_touched() {
    for (Stack { fixture, base, merge, .. }, store) in both_stores() {
        // Merging a third side into `merge` widens its conflict in a.txt.
        let third = fixture.commit_on(&[&base], "third", &[("a.txt", b"third\n")]);
        let wider = fixture.commit_merged(&[&merge, &third], "wider", &[]);
        let listed = open(&fixture).stack(Some(&wider.commit)).expect("the stack is listed");
        assert_eq!(listed.len(), 1, "{store}");
        assert_eq!(listed[0].paths, [inherited(&merge, Origin::Unlisted, false)], "{store}");
    }
}

/// jj holds each path of a commit with the same number of sides. A conflict in one file thus adds
/// sides that cancel out to the conflict in another file.
#[test]
fn a_conflict_in_another_file_leaves_an_inherited_conflict_untouched() {
    let fixture = Fixture::new();
    let files = |a: &'static [u8], b: &'static [u8]| [("a.txt", a), ("b.txt", b)];
    let base = fixture.commit_on(&[], "base", &files(b"base\n", b"base\n"));
    let left = fixture.commit_on(&[&base], "left", &files(b"left\n", b"left\n"));
    let right = fixture.commit_on(&[&base], "right", &files(b"right\n", b"base\n"));
    let merge = fixture.commit_merged(&[&left, &right], "merge", &[]);
    let side = fixture.commit_on(&[&base], "side", &files(b"base\n", b"side\n"));
    let top = fixture.commit_merged(&[&merge, &side], "top", &[]);
    let revset = format!("{} | {}", merge.commit, top.commit);
    let listed = open(&fixture).stack(Some(&revset)).expect("the stack is listed");
    assert_eq!(
        listed[0].paths,
        [inherited(&merge, Origin::Listed(id(&merge)), true), own("b.txt")]
    );
}

/// The fixture's commit time, 2001-02-03T04:05:06 UTC, in seconds since the epoch.
const FIXTURE_SECONDS: i64 = 981_173_106;

#[test]
fn each_listed_commit_carries_its_full_description_change_id_and_commit_time() {
    const DESCRIPTION: &str = "described\n\nA body\nover two lines.\n";
    let Stack { fixture, merge, .. } = stack(Fixture::new());
    let described = fixture.commit_merged(&[&merge], DESCRIPTION, &[]);
    let listed = open(&fixture).stack(Some(&described.commit)).expect("the stack is listed");
    let [commit] = listed.as_slice() else { panic!("one commit, got {listed:?}") };
    assert_eq!(commit.description, DESCRIPTION);
    assert_eq!(commit.change_id, described.change_id);
    assert_eq!(commit.change.summary.as_deref(), Some("described"));
    assert_eq!(commit.time, vcs::Timestamp { seconds: FIXTURE_SECONDS, offset_seconds: 0 });
}

#[test]
fn each_copy_of_a_divergent_change_is_marked_and_no_other_commit() {
    let Stack { fixture, left, right, merge, child, .. } = stack(Fixture::new());
    let copy = fixture.divergent_copy(&merge, &[&left, &right], "merge copy");
    let revset = format!("{} | {} | {}", merge.commit, copy.commit, child.commit);
    let listed = open(&fixture).stack(Some(&revset)).expect("the stack is listed");
    let divergence = |commit: &Committed| {
        listed.iter().find(|c| c.id == id(commit)).expect("the commit is listed").divergence
    };
    for commit in [&merge, &copy] {
        crate::divergence::assert_numbered(&open(&fixture), commit, divergence(commit));
    }
    assert_eq!(divergence(&child), None);
}

#[test]
fn a_conflicted_commit_that_a_rewrite_replaced_is_listed_as_hidden() {
    let Stack { fixture, left, right, .. } = stack(Fixture::new());
    let merge = fixture.commit_merged(&[&left, &right], "merge again", &[]);
    let list = |commit: &Committed| {
        let listed = open(&fixture).stack(Some(&commit.commit)).expect("the stack is listed");
        listed.into_iter().map(|c| (c.id, c.hidden, c.divergence)).collect::<Vec<_>>()
    };
    assert_eq!(list(&merge), [(id(&merge), false, None)]);
    fixture.amend(&merge, &[("a.txt", MERGED)]);
    assert_eq!(list(&merge), [(id(&merge), true, None)]);
}

/// The name of the commit where the conflict of `a.txt` in `commit` arises.
fn arises(fixture: &Fixture, commit: &Committed) -> Option<String> {
    let listed = open(fixture).stack(Some(&commit.commit)).expect("the stack is listed");
    listed[0].paths[0].arises.clone()
}

#[test]
fn an_inherited_conflict_that_arises_in_a_hidden_commit_names_its_change_in_brief_and_its_commit() {
    /// Spec §7.5.1: the characters of the change ID before the commit ID.
    const BRIEF: usize = 4;
    let Stack { fixture, left, right, .. } = stack(Fixture::new());
    let origin = fixture.commit_merged(&[&left, &right], "origin", &[]);
    let heir = fixture.commit_merged(&[&origin], "heir", &[]);
    fixture.amend(&origin, &[("a.txt", MERGED)]);
    let (change, commit) = (&origin.change_id[..BRIEF], &origin.commit[..vcs_jj::SHORT_ID]);
    assert_eq!(arises(&fixture, &heir), Some(format!("{change} {commit}")));
}

#[test]
fn an_inherited_conflict_that_arises_in_a_divergent_copy_names_the_copy() {
    let Stack { fixture, left, right, .. } = stack(Fixture::new());
    let origin = fixture.commit_merged(&[&left, &right], "origin", &[]);
    let heir = fixture.commit_merged(&[&origin], "heir", &[]);
    fixture.divergent_copy(&origin, &[&left, &right], "copy");
    let name = arises(&fixture, &heir).expect("the conflict is inherited");
    let (change, number) = name.split_once('/').expect("the number of a copy");
    assert_eq!(change, &origin.change_id[..vcs_jj::SHORT_ID]);
    let found = open(&fixture).commits(&format!("{}/{number}", origin.change_id));
    assert_eq!(found.expect("jj finds the copy"), [id(&origin)]);
}

#[test]
fn a_merge_names_the_first_parent_with_the_conflict_and_a_listed_origin_before_it() {
    let Stack { fixture, base, left, right, .. } = stack(Fixture::new());
    let clean = fixture.commit_on(&[&base], "clean", &[("a.txt", BASE)]);
    let one = fixture.commit_merged(&[&left, &right], "one", &[]);
    let two = fixture.commit_merged(&[&left, &right], "two", &[]);
    let top = fixture.commit_merged(&[&clean, &one, &two], "top", &[]);
    let name = |commit: &Committed| Some(commit.change_id[..vcs_jj::SHORT_ID].to_owned());
    assert_eq!(arises(&fixture, &top), name(&one), "neither is listed");
    let revset = format!("{} | {}", top.commit, two.commit);
    let listed = open(&fixture).stack(Some(&revset)).expect("the stack is listed");
    assert_eq!(listed[0].id, id(&top));
    let path = &listed[0].paths[0];
    assert_eq!((&path.origin, &path.arises), (&Origin::Listed(id(&two)), &name(&two)));
}

/// `commit`'s short change ID.
fn name(commit: &Committed) -> String {
    commit.change_id[..vcs_jj::SHORT_ID].to_owned()
}

#[test]
fn a_merge_that_holds_the_conflict_of_its_second_parent_names_that_parent() {
    let Stack { fixture, merge: first, .. } = stack(Fixture::new());
    // `second` descends from `first`, which a commit between them resolves. The merge of the
    // two thus holds the conflict of `second` alone.
    let fixed = fixture.commit_merged(&[&first], "fixed", &[("a.txt", MERGED)]);
    let up = fixture.commit_merged(&[&fixed], "up", &[("a.txt", b"up\n")]);
    let down = fixture.commit_merged(&[&fixed], "down", &[("a.txt", b"down\n")]);
    let second = fixture.commit_merged(&[&up, &down], "second", &[]);
    let top = fixture.commit_merged(&[&first, &second], "top", &[]);
    let listed = open(&fixture).stack(Some(&top.commit)).expect("the stack is listed");
    assert_eq!(listed[0].paths, [inherited(&second, Origin::Unlisted, true)]);
    let revset = format!("{} | {} | {}", top.commit, first.commit, second.commit);
    let listed = open(&fixture).stack(Some(&revset)).expect("the stack is listed");
    assert_eq!(listed[0].id, id(&top));
    assert_eq!(listed[0].paths, [inherited(&second, Origin::Listed(id(&second)), true)]);
    // The conflict goes when the commit that the row names is resolved.
    let resolved = fixture.amend(&second, &[("a.txt", MERGED)]);
    let again = fixture.commit_merged(&[&first, &resolved], "again", &[]);
    assert_eq!(fixture.held_in(&again, "a.txt"), Held::File(MERGED.to_vec()));
}

#[test]
fn a_merge_of_two_conflicts_names_neither_parent() {
    let Stack { fixture, base, left, merge: one, .. } = stack(Fixture::new());
    let third = fixture.commit_on(&[&base], "third", &[("a.txt", b"third\n")]);
    let two = fixture.commit_merged(&[&left, &third], "two", &[]);
    let top = fixture.commit_merged(&[&one, &two], "top", &[]);
    let heir = fixture.commit_merged(&[&top], "heir", &[]);
    let several = |untouched| StackPath {
        path: a_txt().to_owned(),
        origin: Origin::Unlisted,
        arises: None,
        untouched,
    };
    let revset = format!("{}::{} | {}", one.commit, heir.commit, two.commit);
    let listed = open(&fixture).stack(Some(&revset)).expect("the stack is listed");
    let paths = |of: &Committed| {
        &listed.iter().find(|c| c.id == id(of)).expect("the commit is listed").paths
    };
    assert_eq!(paths(&top), &[several(false)]);
    assert!(paths(&top)[0].inherited());
    assert_eq!(paths(&heir), &[several(true)], "a child has the origins of its parent");
}

#[test]
fn a_merge_of_two_conflicts_that_arise_in_one_commit_names_it() {
    let Stack { fixture, base, merge, .. } = stack(Fixture::new());
    let third = fixture.commit_on(&[&base], "third", &[("a.txt", b"third\n")]);
    let fourth = fixture.commit_on(&[&base], "fourth", &[("a.txt", b"fourth\n")]);
    let one = fixture.commit_merged(&[&merge, &third], "one", &[]);
    let two = fixture.commit_merged(&[&merge, &fourth], "two", &[]);
    let top = fixture.commit_merged(&[&one, &two], "top", &[]);
    assert_eq!(arises(&fixture, &top), Some(name(&merge)), "no origin is listed");
    let revset = format!("{}::{}", merge.commit, top.commit);
    let listed = open(&fixture).stack(Some(&revset)).expect("the stack is listed");
    assert_eq!(listed[0].paths, [inherited(&merge, Origin::Listed(id(&merge)), false)]);
}

#[test]
fn a_revset_without_conflicts_lists_nothing() {
    let Stack { fixture, left, .. } = stack(Fixture::new());
    let listed = open(&fixture).stack(Some(&left.commit)).expect("the stack is listed");
    assert_eq!(listed, []);
}

#[test]
fn a_resolution_in_an_ancestor_clears_the_inherited_conflicts_and_moves_the_working_copy() {
    for (Stack { fixture, merge, child, .. }, store) in both_stores() {
        let wc = fixture.working_copy_commit();
        let rewrite = open(&fixture)
            .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, false)
            .expect("the resolution is written");
        assert!(rewrite.written && rewrite.resolved, "{store}: {rewrite:?}");
        assert!(short(&merge.change_id, rewrite.target.id(IdKind::Change)), "{store}");
        let effects = effects(&rewrite.rewritten);
        assert_eq!(effects.len(), 2, "{store}: {effects:?}");
        for ((change, before, after), expected) in effects.iter().zip([&child, &wc]) {
            assert!(short(&expected.change_id, change), "{store}: {change}");
            assert_eq!((before.as_slice(), after.as_slice()), (&["a.txt".to_owned()][..], &[][..]));
        }
        for commit in [&merge, &child, &wc] {
            let latest = fixture.latest(commit);
            assert_eq!(fixture.held_in(&latest, "a.txt"), Held::File(MERGED.to_vec()), "{store}");
        }
        assert_eq!(fixture.held_in(&fixture.latest(&child), "b.txt"), Held::File(b"b\n".to_vec()));
        let on_disk = std::fs::read(fixture.root().join("a.txt")).expect("a.txt reads");
        assert_eq!(on_disk, MERGED, "{store}: the working copy is checked out");
        let change = rewrite.target.id(IdKind::Change);
        assert_eq!(
            fixture.operations()[0].description,
            format!("resolve a.txt in {change} in triad"),
            "{store}"
        );
        // jj reads its working copy as fresh: a snapshot finds nothing to record.
        let operations = fixture.operation_count();
        vcs::Repository::snapshot(&mut open(&fixture)).expect("the snapshot runs");
        assert_eq!(fixture.operation_count(), operations, "{store}");
    }
}

#[test]
fn git_s_head_follows_the_rebased_parent_of_the_working_copy() {
    let Stack { fixture, merge, child, .. } = stack(Fixture::colocated());
    open(&fixture)
        .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, false)
        .expect("the resolution is written");
    let git = gix::open(fixture.root()).expect("git's repository opens");
    let head = git.head_id().expect("git has a HEAD").to_string();
    assert_eq!(head, fixture.latest(&child).commit);
}

#[test]
fn markers_saved_back_unchanged_keep_the_conflict_and_write_no_operation() {
    for (Stack { fixture, merge, .. }, store) in both_stores() {
        let operations = fixture.operation_count();
        let rewrite = open(&fixture)
            .write_conflict(&id(&merge), a_txt(), MARKERS, MARKER_LENGTH, false)
            .expect("the markers are written");
        assert!(!rewrite.written && !rewrite.resolved, "{store}: {rewrite:?}");
        assert_eq!(rewrite.sides, Some(2), "{store}");
        assert_eq!(fixture.held_in(&fixture.latest(&merge), "a.txt"), Held::Conflict, "{store}");
        assert_eq!(fixture.operation_count(), operations, "{store}");
    }
}

#[test]
fn markers_with_one_side_edited_stay_a_conflict_with_the_edit() {
    let Stack { fixture, merge, .. } = stack(Fixture::new());
    let edited = String::from_utf8(MARKERS.to_vec()).expect("UTF-8").replace("left\n", "LEFT\n");
    let rewrite = open(&fixture)
        .write_conflict(&id(&merge), a_txt(), edited.as_bytes(), MARKER_LENGTH, false)
        .expect("the markers are written");
    assert!(rewrite.written && !rewrite.resolved, "{rewrite:?}");
    let conflict = open(&fixture)
        .conflict_at(&id(&fixture.latest(&merge)), a_txt())
        .expect("the conflict reads")
        .expect("a.txt stays conflicted");
    let sides: Vec<_> = conflict.sides.iter().map(|side| side.content.clone()).collect();
    let file = |bytes: &[u8]| vcs::TermContent::File { bytes: bytes.to_vec(), executable: false };
    assert_eq!(sides, [file(b"LEFT\n"), file(RIGHT)]);
}

#[test]
fn a_child_s_parent_conflicts_are_its_parents_conflicts_at_the_path() {
    for (Stack { fixture, merge, child, .. }, store) in both_stores() {
        let repo = open(&fixture);
        let file =
            |bytes: &[u8]| vcs::TermContent::File { bytes: bytes.to_vec(), executable: false };
        let parents = repo.parent_conflicts_at(&id(&child), a_txt()).expect("the parents read");
        let terms: Vec<(Vec<_>, Vec<_>)> = parents
            .iter()
            .map(|c| {
                let contents = |terms: &[vcs::ConflictTerm]| {
                    terms.iter().map(|t| t.content.clone()).collect::<Vec<_>>()
                };
                (contents(&c.sides), contents(&c.bases))
            })
            .collect();
        assert_eq!(terms, [(vec![file(LEFT), file(RIGHT)], vec![file(BASE)])], "{store}");
        // `merge`'s parents hold a.txt resolved, and no parent holds b.txt.
        assert_eq!(repo.parent_conflicts_at(&id(&merge), a_txt()).expect("read"), [], "{store}");
        let b_txt = Utf8Path::new("b.txt");
        assert_eq!(repo.parent_conflicts_at(&id(&child), b_txt).expect("read"), [], "{store}");
    }
}

#[test]
fn a_path_resolved_beside_another_conflict_reports_resolved() {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("a.txt", BASE), ("c.txt", BASE)]);
    let left = fixture.commit_on(&[&base], "left", &[("a.txt", LEFT), ("c.txt", LEFT)]);
    let right = fixture.commit_on(&[&base], "right", &[("a.txt", RIGHT), ("c.txt", RIGHT)]);
    let merge = fixture.commit_merged(&[&left, &right], "merge", &[]);
    let rewrite = open(&fixture)
        .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, false)
        .expect("the resolution is written");
    assert!(rewrite.written && rewrite.resolved, "{rewrite:?}");
    assert_eq!(rewrite.sides, Some(1));
    assert_eq!(fixture.held_in(&fixture.latest(&merge), "c.txt"), Held::Conflict);
}

#[test]
fn an_immutable_commit_is_refused_before_anything_is_written() {
    let Stack { fixture, merge, .. } = stack(Fixture::new());
    fixture.set_tag("v1", &merge);
    // An edit on disk a snapshot would record.
    fixture.write("b.txt", b"edited\n");
    let operations = fixture.operation_count();
    let refused = open(&fixture).write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, false);
    assert!(
        matches!(&refused, Err(VcsError::Immutable(commit)) if merge.commit.starts_with(commit.as_str())),
        "{refused:?}"
    );
    assert_eq!(fixture.held_in(&merge, "a.txt"), Held::Conflict);
    assert_eq!(fixture.operation_count(), operations);
}

#[test]
fn the_user_s_immutable_heads_replace_jj_s_default() {
    let Stack { fixture, merge, child, .. } = stack(Fixture::new());
    let dir = tempfile::tempdir().expect("a temporary directory");
    let config = dir.path().join("config.toml");
    let with = |toml: &str| {
        std::fs::write(&config, toml).expect("the config is written");
        let environment = std::collections::HashMap::from([(
            "JJ_CONFIG".to_owned(),
            config.to_str().expect("UTF-8").to_owned(),
        )]);
        fixture.open().with_config(ConfigEnv { environment, ..ConfigEnv::default() })
    };
    let toml = format!("[revset-aliases]\n\"immutable_heads()\" = \"{}\"\n", child.commit);
    let refused = with(&toml).write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, false);
    assert!(matches!(refused, Err(VcsError::Immutable(_))), "{refused:?}");
    fixture.set_tag("v1", &merge);
    let toml = "[revset-aliases]\n\"immutable_heads()\" = \"none()\"\n";
    let rewrite = with(toml)
        .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, false)
        .expect("a tag no longer makes the commit immutable");
    assert!(rewrite.written);
}

#[test]
fn mine_in_the_user_s_immutable_heads_names_the_user_s_commits() {
    // jj's documented setting: commits by others are immutable. The fixture's commits are
    // by triad@example.com.
    const OTHERS_IMMUTABLE: &str = "[revset-aliases]\n\"immutable_heads()\" = \
                                    \"builtin_immutable_heads() | (trunk().. & ~mine())\"\n";
    let Stack { fixture, merge, child, .. } = stack(Fixture::new());
    let wc = fixture.working_copy_commit();
    let dir = tempfile::tempdir().expect("a temporary directory");
    let config = dir.path().join("config.toml");
    let as_user = |email: &str| {
        let toml = format!("{OTHERS_IMMUTABLE}[user]\nemail = \"{email}\"\n");
        std::fs::write(&config, toml).expect("the config is written");
        let environment = std::collections::HashMap::from([(
            "JJ_CONFIG".to_owned(),
            config.to_str().expect("UTF-8").to_owned(),
        )]);
        fixture.open().with_config(ConfigEnv { environment, ..ConfigEnv::default() })
    };
    let refused = as_user("other@example.com").write_conflict(
        &id(&merge),
        a_txt(),
        MERGED,
        MARKER_LENGTH,
        true,
    );
    assert!(matches!(refused, Err(VcsError::Immutable(_))), "{refused:?}");
    let listed = as_user("triad@example.com").stack(None).expect("the stack lists");
    assert_eq!(
        listed.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        [wc.commit.as_str(), child.commit.as_str(), merge.commit.as_str()]
    );
    let rewrite = as_user("triad@example.com")
        .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, true)
        .expect("the user's own commit is mutable");
    assert!(rewrite.resolved, "{rewrite:?}");
}

#[test]
fn a_path_resolved_in_the_commit_is_refused() {
    let Stack { fixture, left, .. } = stack(Fixture::new());
    let refused = open(&fixture).write_conflict(&id(&left), a_txt(), MERGED, MARKER_LENGTH, false);
    assert!(
        matches!(&refused, Err(VcsError::NotConflicted { path, .. }) if path == "a.txt"),
        "{refused:?}"
    );
}

#[test]
fn a_dry_run_reports_the_effect_and_writes_nothing() {
    let Stack { fixture, merge, child, .. } = stack(Fixture::new());
    let operations = fixture.operation_count();
    let rewrite = open(&fixture)
        .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, true)
        .expect("the dry run runs");
    assert!(!rewrite.written && rewrite.resolved, "{rewrite:?}");
    let effects = effects(&rewrite.rewritten);
    assert!(short(&child.change_id, &effects[0].0), "{effects:?}");
    assert_eq!(
        (effects[0].1.as_slice(), effects[0].2.as_slice()),
        (&["a.txt".to_owned()][..], &[][..])
    );
    assert_eq!(fixture.operation_count(), operations);
    assert_eq!(fixture.held_in(&merge, "a.txt"), Held::Conflict);
}

#[test]
fn a_dry_run_records_an_edit_on_disk_as_a_snapshot_and_writes_nothing_else() {
    let Stack { fixture, merge, .. } = stack(Fixture::new());
    fixture.write("b.txt", b"edited\n");
    let operations = fixture.operation_count();
    let rewrite = open(&fixture)
        .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, true)
        .expect("the dry run runs");
    assert!(!rewrite.written && rewrite.resolved, "{rewrite:?}");
    assert_eq!(fixture.operation_count(), operations + 1);
    assert!(fixture.operations()[0].is_snapshot, "the one operation is the snapshot");
    assert_eq!(fixture.held_in(&merge, "a.txt"), Held::Conflict);
    assert_eq!(fixture.latest(&merge).commit, merge.commit);
}

fn changed_refusal(result: Result<vcs_jj::Rewrite, VcsError>) -> String {
    match result {
        Err(VcsError::Backend { source, .. }) => match source.downcast_ref::<vcs_jj::JjError>() {
            Some(error @ vcs_jj::JjError::ConflictChanged { .. }) => error.to_string(),
            _ => panic!("expected ConflictChanged, got {source}"),
        },
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_conflict_changed_since_it_was_read_is_refused_and_nothing_is_written() {
    let Stack { fixture, merge, .. } = stack(Fixture::new());
    // Another writer edits one side of the conflict after triad read it from `merge`.
    let edited = String::from_utf8(MARKERS.to_vec()).expect("UTF-8").replace("left\n", "LEFT\n");
    open(&fixture)
        .write_conflict(&id(&merge), a_txt(), edited.as_bytes(), MARKER_LENGTH, false)
        .expect("the edit is written");
    let operations = fixture.operation_count();
    let refused = changed_refusal(open(&fixture).write_conflict(
        &id(&merge),
        a_txt(),
        MERGED,
        MARKER_LENGTH,
        false,
    ));
    let change = refused
        .strip_prefix("a.txt in ")
        .and_then(|rest| rest.strip_suffix(" changed since triad read it; nothing is written"))
        .unwrap_or_else(|| panic!("{refused}"));
    assert!(merge.change_id.starts_with(change), "{change} names {}", merge.change_id);
    assert_eq!(fixture.held_in(&fixture.latest(&merge), "a.txt"), Held::Conflict);
    assert_eq!(fixture.operation_count(), operations);
}

#[test]
fn a_bit_changed_in_a_cancelled_term_since_it_was_read_is_refused() {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("a.txt", BASE)]);
    let left = fixture.commit_on(&[&base], "left", &[("a.txt", LEFT)]);
    let right = fixture.commit_on(&[&base], "right", &[("a.txt", RIGHT)]);
    let same = fixture.commit_on(&[&base], "same", &[("a.txt", BASE)]);
    // The third side holds the base: jj drops it with its base, so two sides show.
    let merge = fixture.commit_merged(&[&left, &right, &same], "merge", &[]);
    // Another writer makes the dropped side executable. Its content still cancels, but a
    // resolved file now takes the bit.
    fixture.amend_entries(&same, &[("a.txt", vcs::testing::Entry::Executable(BASE))]);
    let operations = fixture.operation_count();
    let refused = changed_refusal(open(&fixture).write_conflict(
        &id(&merge),
        a_txt(),
        MERGED,
        MARKER_LENGTH,
        false,
    ));
    assert!(refused.ends_with(" changed since triad read it; nothing is written"), "{refused}");
    assert_eq!(fixture.held_in(&fixture.latest(&merge), "a.txt"), Held::Conflict);
    assert_eq!(fixture.operation_count(), operations);
}

#[test]
fn a_conflict_resolved_since_it_was_read_is_refused() {
    let Stack { fixture, merge, .. } = stack(Fixture::new());
    fixture.amend(&merge, &[("a.txt", b"other\n")]);
    fixture.check_out_to_disk();
    let refused = changed_refusal(open(&fixture).write_conflict(
        &id(&merge),
        a_txt(),
        MERGED,
        MARKER_LENGTH,
        false,
    ));
    assert!(refused.starts_with("a.txt in "), "{refused}");
    assert_eq!(fixture.held_in(&fixture.latest(&merge), "a.txt"), Held::File(b"other\n".to_vec()));
}

#[test]
fn a_commit_rewritten_elsewhere_with_the_conflict_unchanged_takes_the_save() {
    let Stack { fixture, merge, .. } = stack(Fixture::new());
    fixture.edit(&merge);
    fixture.check_out_to_disk();
    // The snapshot before the write rewrites `merge` with this file; a.txt's conflict stays.
    fixture.write("c.txt", b"c\n");
    let rewrite = open(&fixture)
        .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, false)
        .expect("the resolution is written");
    assert!(rewrite.written && rewrite.resolved, "{rewrite:?}");
    let latest = fixture.latest(&merge);
    assert_eq!(fixture.held_in(&latest, "a.txt"), Held::File(MERGED.to_vec()));
    assert_eq!(fixture.held_in(&latest, "c.txt"), Held::File(b"c\n".to_vec()));
}

#[test]
fn the_stack_snapshots_the_working_copy_first() {
    let Stack { fixture, merge, child, .. } = stack(Fixture::new());
    // Resolved on disk, with no jj command since: jj would list the working copy as clear.
    std::fs::write(fixture.root().join("a.txt"), MERGED).expect("a.txt is written");
    let listed = open(&fixture).stack(None).expect("the stack is listed");
    let ids: Vec<&str> = listed.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, [&child.commit, &merge.commit]);
}

#[test]
fn a_conflict_of_a_file_and_a_symlink_is_refused_as_not_a_conflict_of_files() {
    use vcs::testing::Entry;
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("a.txt", BASE)]);
    let left = fixture.commit_on(&[&base], "left", &[("a.txt", LEFT)]);
    let right =
        fixture.commit_entries_on(&[&base], "right", &[("a.txt", Entry::Symlink("elsewhere"))]);
    let merge = fixture.commit_merged(&[&left, &right], "merge", &[]);
    let result = open(&fixture).write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, false);
    let message = match result {
        Err(VcsError::Backend { source, .. }) => source.to_string(),
        other => panic!("expected a refusal, got {other:?}"),
    };
    assert_eq!(message, "a.txt is not a conflict of files");
}

#[test]
fn a_save_into_one_copy_of_a_divergent_change_rewrites_that_copy_alone() {
    for (Stack { fixture, left, right, merge, .. }, store) in both_stores() {
        let copy = fixture.divergent_copy(&merge, &[&left, &right], "merge copy");
        let rewrite = open(&fixture)
            .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, false)
            .expect("the resolution is written");
        assert!(rewrite.written && rewrite.resolved, "{store}: {rewrite:?}");
        let merged = Held::File(MERGED.to_vec());
        assert_eq!(fixture.held_in(&described(&fixture, "merge"), "a.txt"), merged, "{store}");
        assert_eq!(fixture.held_in(&described(&fixture, "child"), "a.txt"), merged, "{store}");
        let untouched = described(&fixture, "merge copy");
        assert_eq!(untouched.commit, copy.commit, "{store}: the other copy is not rewritten");
        assert_eq!(fixture.held_in(&untouched, "a.txt"), Held::Conflict, "{store}");
    }
}

#[test]
fn each_copy_of_a_divergent_descendant_reports_its_own_conflicts() {
    let Stack { fixture, base, merge, child, .. } = stack(Fixture::new());
    let wc = fixture.working_copy_commit();
    // The copy merges `merge` with a third side of a.txt: it stays conflicted after `merge`
    // resolves, while `child` resolves.
    let other = fixture.commit_on(&[&base], "other", &[("a.txt", b"other\n")]);
    fixture.divergent_copy(&child, &[&merge, &other], "child copy");
    let rewrite = open(&fixture)
        .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, true)
        .expect("the dry run runs");
    let named = |change: &str| {
        if short(&child.change_id, change) {
            "child"
        } else if short(&wc.change_id, change) {
            "working copy"
        } else {
            panic!("{change} is neither child nor the working copy")
        }
    };
    let mut found: Vec<_> = effects(&rewrite.rewritten)
        .into_iter()
        .map(|(change, before, after)| (named(&change), before, after))
        .collect();
    found.sort();
    let a = || vec!["a.txt".to_owned()];
    assert_eq!(found, [("child", a(), vec![]), ("child", a(), a()), ("working copy", a(), vec![])]);
}

/// `MARKERS` with `from` replaced by `to` in one side.
fn markers_with(from: &str, to: &str) -> Vec<u8> {
    let markers = String::from_utf8(MARKERS.to_vec()).expect("UTF-8");
    let edited = markers.replacen(from, to, 1);
    assert_ne!(edited, markers, "{from:?} is in the markers");
    edited.into_bytes()
}

/// The sides of the conflict at `a.txt` in `commit`.
fn sides_in(fixture: &Fixture, commit: &Committed) -> Vec<vcs::TermContent> {
    open(fixture)
        .conflict_at(&id(commit), a_txt())
        .expect("the conflict reads")
        .expect("a.txt is conflicted")
        .sides
        .into_iter()
        .map(|side| side.content)
        .collect()
}

fn file(bytes: &[u8]) -> vcs::TermContent {
    vcs::TermContent::File { bytes: bytes.to_vec(), executable: false }
}

#[test]
fn a_write_names_the_commit_it_wrote_and_a_dry_run_none() {
    let Stack { fixture, merge, .. } = stack(Fixture::new());
    let dry = open(&fixture)
        .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, true)
        .expect("the dry run runs");
    assert_eq!(dry.latest, None);
    let unchanged = open(&fixture)
        .write_conflict(&id(&merge), a_txt(), MARKERS, MARKER_LENGTH, false)
        .expect("the markers are written");
    assert_eq!(unchanged.latest, Some(id(&merge)), "a write that changes nothing keeps the commit");
    let rewrite = open(&fixture)
        .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, false)
        .expect("the resolution is written");
    let latest = fixture.latest(&merge);
    assert_ne!(latest.commit, merge.commit);
    assert_eq!(rewrite.latest, Some(id(&latest)));
}

#[test]
fn a_second_write_after_one_that_kept_markers_takes_the_save() {
    for (Stack { fixture, merge, .. }, store) in both_stores() {
        let first = open(&fixture)
            .write_conflict(
                &id(&merge),
                a_txt(),
                &markers_with("left\n", "LEFT\n"),
                MARKER_LENGTH,
                false,
            )
            .expect("the first save is written");
        let held = first.latest.expect("the first save names its commit");
        let second = open(&fixture)
            .write_conflict_since(&id(&merge), &held, a_txt(), MERGED, MARKER_LENGTH, false)
            .expect("the second save is written");
        assert!(second.written && second.resolved, "{store}: {second:?}");
        let latest = fixture.latest(&merge);
        assert_eq!(second.latest, Some(id(&latest)), "{store}");
        assert_eq!(fixture.held_in(&latest, "a.txt"), Held::File(MERGED.to_vec()), "{store}");
    }
}

#[test]
fn a_second_write_parses_its_markers_against_the_conflict_triad_read() {
    let Stack { fixture, merge, .. } = stack(Fixture::new());
    let first = open(&fixture)
        .write_conflict(
            &id(&merge),
            a_txt(),
            &markers_with("left\n", "LEFT\n"),
            MARKER_LENGTH,
            false,
        )
        .expect("the first save is written");
    let held = first.latest.expect("the first save names its commit");
    // The whole file again, from the sides triad read: the left edit is undone and the right
    // one made.
    open(&fixture)
        .write_conflict_since(
            &id(&merge),
            &held,
            a_txt(),
            &markers_with("right\n", "RIGHT\n"),
            MARKER_LENGTH,
            false,
        )
        .expect("the second save is written");
    assert_eq!(sides_in(&fixture, &fixture.latest(&merge)), [file(LEFT), file(b"RIGHT\n")]);
}

#[test]
fn markers_written_after_a_resolving_save_make_the_path_a_conflict_again() {
    let Stack { fixture, merge, .. } = stack(Fixture::new());
    let first = open(&fixture)
        .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, false)
        .expect("the resolution is written");
    let held = first.latest.expect("the first save names its commit");
    let second = open(&fixture)
        .write_conflict_since(&id(&merge), &held, a_txt(), MARKERS, MARKER_LENGTH, false)
        .expect("the markers are written");
    assert!(second.written && !second.resolved, "{second:?}");
    assert_eq!(second.sides, Some(2));
    assert_eq!(sides_in(&fixture, &fixture.latest(&merge)), [file(LEFT), file(RIGHT)]);
}

#[test]
fn a_change_by_another_writer_after_triad_s_save_is_refused() {
    let Stack { fixture, merge, .. } = stack(Fixture::new());
    let first = open(&fixture)
        .write_conflict(
            &id(&merge),
            a_txt(),
            &markers_with("left\n", "LEFT\n"),
            MARKER_LENGTH,
            false,
        )
        .expect("the first save is written");
    let held = first.latest.expect("the first save names its commit");
    // Another writer edits the right side of the conflict triad's save left.
    let theirs = String::from_utf8(markers_with("left\n", "LEFT\n"))
        .expect("UTF-8")
        .replacen("right\n", "THEIRS\n", 1);
    open(&fixture)
        .write_conflict(
            &id(&fixture.latest(&merge)),
            a_txt(),
            theirs.as_bytes(),
            MARKER_LENGTH,
            false,
        )
        .expect("the other writer's edit is written");
    let operations = fixture.operation_count();
    changed_refusal(open(&fixture).write_conflict_since(
        &id(&merge),
        &held,
        a_txt(),
        MERGED,
        MARKER_LENGTH,
        false,
    ));
    assert_eq!(sides_in(&fixture, &fixture.latest(&merge)), [file(b"LEFT\n"), file(b"THEIRS\n")]);
    assert_eq!(fixture.operation_count(), operations);
}

/// A checkout that fails after the operation is written leaves the commit rewritten: the
/// write reports it written, with a stale working copy, and jj then asks for
/// `jj workspace update-stale`. Unix only: a read-only directory blocks the checkout.
#[cfg(unix)]
#[test]
fn a_checkout_that_fails_after_the_write_reports_it_written_with_a_stale_working_copy() {
    use std::os::unix::fs::PermissionsExt as _;
    const READ_ONLY_DIR: u32 = 0o555;
    const WRITABLE_DIR: u32 = 0o755;

    let Stack { fixture, merge, .. } = stack(Fixture::new());
    let root = fixture.root().as_std_path().to_owned();
    let set_mode = |mode| {
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(mode)).expect("chmod");
    };
    set_mode(READ_ONLY_DIR);
    let result = open(&fixture).write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, false);
    set_mode(WRITABLE_DIR);
    let rewrite = result.expect("the write is reported");
    assert!(rewrite.written && rewrite.resolved && rewrite.stale, "{rewrite:?}");
    let latest = fixture.latest(&merge);
    assert_eq!(rewrite.latest, Some(id(&latest)));
    assert_eq!(fixture.held_in(&latest, "a.txt"), Held::File(MERGED.to_vec()));
    let error =
        vcs::Repository::snapshot(&mut open(&fixture)).expect_err("the working copy is stale");
    assert!(matches!(&error, VcsError::StaleWorkspace(_)), "{error:?}");
}

#[test]
fn a_write_that_checks_out_reports_a_fresh_working_copy() {
    let Stack { fixture, merge, .. } = stack(Fixture::new());
    let rewrite = open(&fixture)
        .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, false)
        .expect("the resolution is written");
    assert!(rewrite.written && !rewrite.stale, "{rewrite:?}");
}

/// The refusal of a write bound to a preview the repository has moved past, as its text.
fn moved_refusal(result: Result<vcs_jj::Rewrite, VcsError>) -> String {
    match result {
        Err(VcsError::Backend { source, .. }) => match source.downcast_ref::<vcs_jj::JjError>() {
            Some(error @ vcs_jj::JjError::ChangedSincePreview(_)) => error.to_string(),
            _ => panic!("expected ChangedSincePreview, got {source}"),
        },
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_write_bound_to_its_preview_is_refused_once_the_repository_moves() {
    let Stack { fixture, merge, .. } = stack(Fixture::new());
    let preview = open(&fixture)
        .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, true)
        .expect("previewed");
    // The child and the working copy on it.
    assert_eq!(preview.rewritten.len(), 2, "{preview:?}");
    // A third descendant lands after the preview the user confirmed.
    fixture.commit_merged(&[&merge], "late", &[("c.txt", b"c\n")]);
    let operations = fixture.operation_count();
    let refusal = moved_refusal(open(&fixture).write_conflict_at(
        &id(&merge),
        &id(&merge),
        a_txt(),
        MERGED,
        MARKER_LENGTH,
        &preview.operation,
    ));
    let short = &preview.operation[..vcs_jj::SHORT_ID];
    assert_eq!(
        refusal,
        format!(
            "the repository changed since the preview at operation {short}; nothing is written"
        )
    );
    assert_eq!(fixture.operation_count(), operations);
    assert_eq!(fixture.held_in(&fixture.latest(&merge), "a.txt"), Held::Conflict);
}

#[test]
fn a_write_bound_to_its_preview_goes_in_while_the_repository_stays() {
    let Stack { fixture, merge, child, .. } = stack(Fixture::new());
    let preview = open(&fixture)
        .write_conflict(&id(&merge), a_txt(), MERGED, MARKER_LENGTH, true)
        .expect("previewed");
    let rewrite = open(&fixture)
        .write_conflict_at(
            &id(&merge),
            &id(&merge),
            a_txt(),
            MERGED,
            MARKER_LENGTH,
            &preview.operation,
        )
        .expect("written");
    assert!(rewrite.written && rewrite.resolved, "{rewrite:?}");
    assert_eq!(effects(&rewrite.rewritten), effects(&preview.rewritten));
    assert!(short(&child.change_id, &effects(&rewrite.rewritten)[0].0));
    assert_eq!(fixture.held_in(&fixture.latest(&merge), "a.txt"), Held::File(MERGED.to_vec()));
}

/// A stack whose working copy went stale: a resolving write's checkout failed on a
/// read-only root, which is writable again. Unix only, as above.
#[cfg(unix)]
fn stale_stack() -> Stack {
    use std::os::unix::fs::PermissionsExt as _;
    const READ_ONLY_DIR: u32 = 0o555;
    const WRITABLE_DIR: u32 = 0o755;
    let stack = stack(Fixture::new());
    let root = stack.fixture.root().as_std_path().to_owned();
    let set_mode = |mode| {
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(mode)).expect("chmod");
    };
    set_mode(READ_ONLY_DIR);
    let result = open(&stack.fixture).write_conflict(
        &id(&stack.merge),
        a_txt(),
        MERGED,
        MARKER_LENGTH,
        false,
    );
    set_mode(WRITABLE_DIR);
    assert!(result.expect("the write is reported").stale);
    stack
}

#[cfg(unix)]
#[test]
fn updating_a_stale_working_copy_checks_out_the_head_s_commit() {
    let Stack { fixture, .. } = stale_stack();
    let before = std::fs::read(fixture.root().join("a.txt")).expect("a.txt");
    assert_ne!(before, MERGED, "the checkout failed");
    let freshness = open(&fixture).update_stale_working_copy().expect("updated");
    assert_eq!(freshness, vcs_jj::Freshness::Updated);
    assert_eq!(std::fs::read(fixture.root().join("a.txt")).expect("a.txt"), MERGED);
    vcs::Repository::snapshot(&mut open(&fixture)).expect("the working copy is fresh");
    let again = open(&fixture).update_stale_working_copy().expect("nothing to do");
    assert_eq!(again, vcs_jj::Freshness::Fresh);
}

#[test]
fn updating_a_fresh_working_copy_changes_nothing() {
    let Stack { fixture, .. } = stack(Fixture::new());
    let operations = fixture.operation_count();
    let freshness = open(&fixture).update_stale_working_copy().expect("nothing to do");
    assert_eq!(freshness, vcs_jj::Freshness::Fresh);
    assert_eq!(fixture.operation_count(), operations);
}

/// An edit made while the working copy was stale stays on disk: jj's own
/// `jj workspace update-stale` records it, which triad leaves to jj.
#[cfg(unix)]
#[test]
fn a_stale_working_copy_with_edits_on_disk_is_left_to_jj() {
    let Stack { fixture, .. } = stale_stack();
    let edited = fixture.root().join("b.txt");
    std::fs::write(&edited, b"edited while stale\n").expect("write");
    let error = open(&fixture).update_stale_working_copy().expect_err("edits on disk");
    let VcsError::Backend { source, .. } = &error else {
        panic!("expected a refusal, got {error:?}");
    };
    assert_eq!(
        source.downcast_ref::<vcs_jj::JjError>().map(ToString::to_string).as_deref(),
        Some(
            "the working copy holds edits made while it was stale; \
             run jj workspace update-stale to record them"
        )
    );
    assert_eq!(std::fs::read(&edited).expect("b.txt"), b"edited while stale\n");
    let error = vcs::Repository::snapshot(&mut open(&fixture)).expect_err("still stale");
    assert!(matches!(&error, VcsError::StaleWorkspace(_)), "{error:?}");
}
