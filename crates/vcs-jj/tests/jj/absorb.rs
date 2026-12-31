//! `absorb` on jj: the working copy's hunks, each with the ancestor that wrote its lines,
//! moved there on request (spec §7.5.3).

use camino::Utf8PathBuf;
use vcs::testing::Entry;
use vcs::{ChangeInfo, IdKind, VcsError};
use vcs_jj::config::ConfigEnv;
use vcs_jj::testing::{Committed, Fixture, Held, Stored};
use vcs_jj::{
    AbsorbHunk, AbsorbRequest, Absorbed, ChangeKind, Goes, HunkChoice, JjError, JjRepository,
    LineSide, LineTo, Placement, SplitError, SplitRequest, Stay,
};

fn open(fixture: &Fixture) -> JjRepository {
    fixture.open().with_config(ConfigEnv::default())
}

/// `one` writes `a.txt`, `two` on it writes `b.txt`; the working copy sits on `two`,
/// checked out to disk, with `a` and `b` written over the files.
fn stack(a: &[u8], b: &[u8]) -> (Fixture, Committed, Committed) {
    let fixture = Fixture::new();
    let one = fixture.commit_on(&[], "one", &[("a.txt", b"1\n2\n3\n4\n5\n")]);
    let two = fixture.commit_merged(&[&one], "two", &[("b.txt", b"x\ny\nz\n")]);
    fixture.check_out(&[&two]);
    fixture.check_out_to_disk();
    std::fs::write(fixture.root().join("a.txt"), a).expect("a.txt is written");
    std::fs::write(fixture.root().join("b.txt"), b).expect("b.txt is written");
    (fixture, one, two)
}

fn listed(fixture: &Fixture, choices: &[HunkChoice], apply: bool) -> Absorbed {
    open(fixture)
        .absorb(&AbsorbRequest { choices, apply, ..AbsorbRequest::default() })
        .expect("the hunks are listed")
}

/// Each hunk's number, path, line ranges and where it goes: the target's commit ID prefix,
/// or why it stays.
/// Each hunk's number, path, line ranges and where it goes; whole paths are left out.
fn summary(absorbed: &Absorbed) -> Vec<(usize, &str, [usize; 4], String)> {
    absorbed
        .hunks
        .iter()
        .filter(|hunk| hunk.kind == ChangeKind::Hunk)
        .map(|AbsorbHunk { number, path, left, right, goes, .. }| {
            let (left, right) = (left.clone().expect("a hunk"), right.clone().expect("a hunk"));
            (*number, path.as_str(), [left.start, left.end, right.start, right.end], shown(goes))
        })
        .collect()
}

fn shown(goes: &Goes) -> String {
    let prefix = |change: &ChangeInfo| change.id(IdKind::Commit).to_owned();
    match goes {
        Goes::Into(change) => prefix(change),
        Goes::Stays(Stay::NoCommit) => NO_COMMIT.to_owned(),
        Goes::Stays(Stay::WouldConflict(change)) => format!("{WOULD_CONFLICT} {}", prefix(change)),
        Goes::Stays(Stay::Kept) => KEPT.to_owned(),
        Goes::Stays(Stay::WholePath) => WHOLE_PATH.to_owned(),
        Goes::New(commit) => format!("{NEW} {commit}"),
    }
}

/// Each change's number, path, kind and where it goes, whole paths included.
fn kinds(absorbed: &Absorbed) -> Vec<(usize, &str, ChangeKind, String)> {
    absorbed
        .hunks
        .iter()
        .map(|hunk| (hunk.number, hunk.path.as_str(), hunk.kind, shown(&hunk.goes)))
        .collect()
}

const NO_COMMIT: &str = "no commit";
const WOULD_CONFLICT: &str = "would conflict in";
const KEPT: &str = "kept";
const WHOLE_PATH: &str = "whole path";
const NEW: &str = "new commit";

fn into(commit: &Committed) -> String {
    short(commit).to_owned()
}

fn conflicts_in(commit: &Committed) -> String {
    format!("{WOULD_CONFLICT} {}", short(commit))
}

fn short(commit: &Committed) -> &str {
    &commit.commit[..8]
}

#[test]
fn each_hunk_goes_to_the_commit_that_wrote_its_lines() {
    let (fixture, one, two) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    let absorbed = listed(&fixture, &[], false);
    assert_eq!(
        summary(&absorbed),
        [(1, "a.txt", [2, 3, 2, 3], into(&one)), (2, "b.txt", [1, 2, 1, 2], into(&two)),]
    );
    assert!(!absorbed.rewrite.written);
    assert_eq!(
        fixture.held_in(&fixture.latest(&one), "a.txt"),
        Held::File(b"1\n2\n3\n4\n5\n".to_vec())
    );
}

#[test]
fn each_hunk_carries_its_lines_before_and_after() {
    let (fixture, ..) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nY2\nz\n");
    let texts: Vec<_> =
        listed(&fixture, &[], false).hunks.into_iter().map(|h| (h.before, h.after)).collect();
    assert_eq!(
        texts,
        [(b"3\n".to_vec(), b"THREE\n".to_vec()), (b"y\n".to_vec(), b"Y\nY2\n".to_vec())]
    );
}

#[test]
fn the_listing_names_the_commits_a_hunk_may_go_into_children_first() {
    let (fixture, one, two) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\ny\nz\n");
    let commits = |absorbed: &Absorbed| -> Vec<String> {
        absorbed.destinations.iter().map(|d| d.id.as_str().to_owned()).collect()
    };
    assert_eq!(commits(&listed(&fixture, &[], false)), [two.commit.clone(), one.commit.clone()]);
    let only_one = open(&fixture)
        .absorb(&AbsorbRequest { into: Some(&one.commit), ..AbsorbRequest::default() })
        .expect("the hunks are listed");
    assert_eq!(commits(&only_one), [one.commit]);
}

#[test]
fn an_insertion_inside_one_commit_s_lines_goes_there() {
    let (fixture, one, _) = stack(b"1\n2\nNEW\n3\n4\n5\n", b"x\ny\nz\n");
    assert_eq!(summary(&listed(&fixture, &[], false)), [(1, "a.txt", [2, 2, 2, 3], into(&one))]);
}

#[test]
fn a_changed_last_line_without_a_newline_counts_as_a_line() {
    let fixture = Fixture::new();
    let one = fixture.commit_on(&[], "one", &[("a.txt", b"1\n2\n3")]);
    fixture.check_out(&[&one]);
    fixture.check_out_to_disk();
    std::fs::write(fixture.root().join("a.txt"), b"1\n2\nTHREE").expect("a.txt is written");
    let absorbed = listed(&fixture, &[], false);
    assert_eq!(summary(&absorbed), [(1, "a.txt", [2, 3, 2, 3], into(&one))]);
    let texts: Vec<_> = absorbed.hunks.into_iter().map(|h| (h.before, h.after)).collect();
    assert_eq!(texts, [(b"3".to_vec(), b"THREE".to_vec())]);
}

#[test]
fn a_hunk_across_two_commits_lines_stays() {
    let fixture = Fixture::new();
    let one = fixture.commit_on(&[], "one", &[("a.txt", b"1\n2\n")]);
    let two = fixture.commit_merged(&[&one], "two", &[("a.txt", b"1\n2\n3\n4\n")]);
    fixture.check_out(&[&two]);
    fixture.check_out_to_disk();
    std::fs::write(fixture.root().join("a.txt"), b"1\nTWO\nTHREE\n4\n").expect("written");
    std::fs::write(fixture.root().join("c.txt"), b"new\n").expect("written");
    let absorbed = listed(&fixture, &[], false);
    assert_eq!(summary(&absorbed), [(1, "a.txt", [1, 3, 1, 3], NO_COMMIT.to_owned())]);
    assert_eq!(kinds(&absorbed)[1..], [(2, "c.txt", ChangeKind::Added, WHOLE_PATH.to_owned())]);
    // An insertion where `one`'s lines end and `two`'s start stays too.
    std::fs::write(fixture.root().join("a.txt"), b"1\n2\nMID\n3\n4\n").expect("written");
    assert_eq!(
        summary(&listed(&fixture, &[], false)),
        [(1, "a.txt", [2, 2, 2, 3], NO_COMMIT.to_owned())]
    );
}

#[test]
fn a_deletion_across_two_commits_lines_stays() {
    // jj's absorb splits it, and each commit then conflicts: the piece in `one` deletes the
    // line next to the lines `two` added.
    let fixture = Fixture::new();
    let one = fixture.commit_on(&[], "one", &[("a.txt", b"1\n2\n")]);
    let two = fixture.commit_merged(&[&one], "two", &[("a.txt", b"1\n2\n3\n4\n")]);
    fixture.check_out(&[&two]);
    fixture.check_out_to_disk();
    std::fs::write(fixture.root().join("a.txt"), b"1\n4\n").expect("written");
    assert_eq!(
        summary(&listed(&fixture, &[], false)),
        [(1, "a.txt", [1, 3, 1, 1], NO_COMMIT.to_owned())]
    );
}

#[test]
fn a_line_from_a_commit_outside_into_stays() {
    // `two` wrote line 3 and lies outside --into, between `one` and the working copy.
    let fixture = Fixture::new();
    let one = fixture.commit_on(&[], "one", &[("a.txt", b"1\n2\n")]);
    let two = fixture.commit_merged(&[&one], "two", &[("a.txt", b"1\n2\n3\n")]);
    fixture.check_out(&[&two]);
    fixture.check_out_to_disk();
    std::fs::write(fixture.root().join("a.txt"), b"1\nTWO\nTHREE\n").expect("written");
    let absorbed = open(&fixture)
        .absorb(&AbsorbRequest { into: Some(&one.commit), ..AbsorbRequest::default() })
        .expect("the hunks are listed");
    assert_eq!(summary(&absorbed), [(1, "a.txt", [1, 3, 1, 3], NO_COMMIT.to_owned())]);
    std::fs::write(fixture.root().join("a.txt"), b"1\n2\nTHREE\n").expect("written");
    let absorbed = open(&fixture)
        .absorb(&AbsorbRequest { into: Some(&one.commit), ..AbsorbRequest::default() })
        .expect("the hunks are listed");
    assert_eq!(summary(&absorbed), [(1, "a.txt", [2, 3, 2, 3], NO_COMMIT.to_owned())]);
}

#[test]
fn move_and_keep_override_a_hunk_s_commit() {
    let (fixture, one, _) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    let choices = [HunkChoice::Keep(1), HunkChoice::Move { hunk: 2, rev: one.commit.clone() }];
    assert_eq!(
        summary(&listed(&fixture, &choices, false)),
        [(1, "a.txt", [2, 3, 2, 3], KEPT.to_owned()), (2, "b.txt", [1, 2, 1, 2], into(&one))]
    );
}

#[test]
fn apply_moves_each_hunk_and_leaves_the_rest_in_the_working_copy() {
    for fixture_kind in ["colocated", "internal"] {
        let fixture =
            if fixture_kind == "colocated" { Fixture::colocated() } else { Fixture::internal() };
        let one = fixture.commit_on(&[], "one", &[("a.txt", b"1\n2\n3\n4\n5\n")]);
        let two = fixture.commit_merged(&[&one], "two", &[("b.txt", b"x\ny\nz\n")]);
        fixture.check_out(&[&two]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("a.txt"), b"1\n2\nTHREE\n4\n5\n").expect("written");
        std::fs::write(fixture.root().join("b.txt"), b"x\nY\nz\n").expect("written");
        std::fs::write(fixture.root().join("c.txt"), b"new\n").expect("written");
        let absorbed = listed(&fixture, &[], true);
        assert!(absorbed.rewrite.written, "{fixture_kind}");
        assert_eq!(
            fixture.held_in(&fixture.latest(&one), "a.txt"),
            Held::File(b"1\n2\nTHREE\n4\n5\n".to_vec()),
            "{fixture_kind}"
        );
        let two_now = fixture.latest(&two);
        assert_eq!(fixture.held_in(&two_now, "b.txt"), Held::File(b"x\nY\nz\n".to_vec()));
        assert_eq!(fixture.held_in(&two_now, "a.txt"), Held::File(b"1\n2\nTHREE\n4\n5\n".to_vec()));
        let wc = fixture.working_copy_commit();
        assert_eq!(fixture.parents_of(&wc), std::slice::from_ref(&two_now.commit));
        assert_eq!(fixture.held_in(&wc, "c.txt"), Held::File(b"new\n".to_vec()));
        assert_eq!(fixture.operations()[0].description, "absorb in triad");
        let on_disk = std::fs::read(fixture.root().join("a.txt")).expect("a.txt reads");
        assert_eq!(on_disk, b"1\n2\nTHREE\n4\n5\n");
    }
}

/// What a repository holds: its visible commits, its working-copy commit, the bookmark
/// `top` and git's refs.
fn state(fixture: &Fixture) -> impl PartialEq + std::fmt::Debug {
    let mut commits: Vec<_> =
        fixture.visible_commits().iter().map(|commit| format!("{commit:?}")).collect();
    commits.sort_unstable();
    (
        commits,
        fixture.working_copy_id(),
        fixture.bookmark("top"),
        fixture.git_refs(),
        fixture.git_head(),
    )
}

#[test]
fn undo_puts_the_commits_and_the_files_back_and_leaves_the_hunks_to_absorb() {
    for (kind, fixture) in [("colocated", Fixture::colocated()), ("internal", Fixture::internal())]
    {
        let one = fixture.commit_on(&[], "one", &[("a.txt", b"1\n2\n3\n4\n5\n")]);
        fixture.set_bookmark("top", &one);
        fixture.check_out(&[&one]);
        fixture.check_out_to_disk();
        std::fs::write(fixture.root().join("a.txt"), b"1\nTWO\n3\nFOUR\n5\n").expect("written");
        let before = listed(&fixture, &[], false);
        let held = state(&fixture);
        let absorbed = listed(&fixture, &[], true);
        assert_ne!(state(&fixture), held, "{kind}");
        let undone = open(&fixture).undo_absorb(&absorbed.rewrite.operation).expect("undone");
        assert!(!undone.stale, "{kind}");
        assert_eq!(state(&fixture), held, "{kind}");
        let on_disk = std::fs::read(fixture.root().join("a.txt")).expect("a.txt reads");
        assert_eq!(on_disk, b"1\nTWO\n3\nFOUR\n5\n", "{kind}");
        // The name `jj undo` and `jj redo` read.
        let name = format!("undo: restore to operation {}", before.operation);
        assert_eq!(fixture.operations()[0].description, name, "{kind}");
        let again = listed(&fixture, &[], false);
        assert_eq!((&again.hunks, &again.at), (&before.hunks, &before.at), "{kind}");
        // A second undo names the same operation, not the first undo.
        let absorbed = listed(&fixture, &[HunkChoice::Keep(2)], true);
        open(&fixture).undo_absorb(&absorbed.rewrite.operation).expect("undone again");
        assert_eq!(fixture.operations()[0].description, name, "{kind}");
    }
}

#[test]
fn undo_after_anything_followed_the_absorb_is_refused_and_restores_nothing() {
    const REFUSED: &str =
        "the repository changed since the absorb, which is not undone; see jj op log";
    let refused = |fixture: &Fixture, at: &str| match open(fixture)
        .undo_absorb(at)
        .expect_err("the undo is refused")
    {
        VcsError::Backend { source, .. } => source.to_string(),
        other => panic!("{other:?}"),
    };
    let (fixture, one, _) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\ny\nz\n");
    let listing = listed(&fixture, &[], false);
    assert_eq!(refused(&fixture, &listing.operation), REFUSED, "nothing is applied");
    fixture.set_bookmark("top", &one);
    assert_eq!(refused(&fixture, &listing.operation), REFUSED, "another operation is last");
    assert_eq!(fixture.bookmark("top"), Some(one.commit.clone()));
    let earlier = listed(&fixture, &[], true);
    std::fs::write(fixture.root().join("a.txt"), b"1\n2\nTHREE\n4\nFIVE\n").expect("written");
    let absorbed = listed(&fixture, &[], true);
    assert_eq!(refused(&fixture, &earlier.rewrite.operation), REFUSED, "another absorb is last");
    // An edit on disk since: the undo would lose it.
    std::fs::write(fixture.root().join("b.txt"), b"edited\n").expect("written");
    assert_eq!(refused(&fixture, &absorbed.rewrite.operation), REFUSED);
    let on_disk = std::fs::read(fixture.root().join("b.txt")).expect("b.txt reads");
    assert_eq!(on_disk, b"edited\n");
    assert_eq!(
        fixture.held_in(&fixture.latest(&one), "a.txt"),
        Held::File(b"1\n2\nTHREE\n4\nFIVE\n".to_vec())
    );
}

#[test]
fn an_emptied_working_copy_is_replaced_by_a_new_one_on_its_parent() {
    let (fixture, one, two) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\ny\nz\n");
    let before = fixture.working_copy_commit();
    let absorbed = listed(&fixture, &[], true);
    assert!(absorbed.rewrite.written && absorbed.rewrite.resolved);
    let wc = fixture.working_copy_commit();
    assert_ne!(wc.change_id, before.change_id);
    assert_eq!(fixture.parents_of(&wc), [fixture.latest(&two).commit]);
    assert_eq!(
        fixture.held_in(&fixture.latest(&one), "a.txt"),
        Held::File(b"1\n2\nTHREE\n4\n5\n".to_vec())
    );
}

#[test]
fn paths_limit_the_hunks() {
    let (fixture, _, two) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    let absorbed = open(&fixture)
        .absorb(&AbsorbRequest { paths: &[Utf8PathBuf::from("b.txt")], ..AbsorbRequest::default() })
        .expect("the hunks are listed");
    assert_eq!(summary(&absorbed), [(1, "b.txt", [1, 2, 1, 2], into(&two))]);
}

#[test]
fn into_limits_the_commits() {
    let (fixture, _, two) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    let absorbed = open(&fixture)
        .absorb(&AbsorbRequest { into: Some(&two.commit), ..AbsorbRequest::default() })
        .expect("the hunks are listed");
    assert_eq!(
        summary(&absorbed),
        [(1, "a.txt", [2, 3, 2, 3], NO_COMMIT.to_owned()), (2, "b.txt", [1, 2, 1, 2], into(&two))]
    );
}

#[test]
fn a_destination_whose_change_is_divergent_is_marked() {
    let (fixture, one, two) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    fixture.divergent_copy(&one, &[], "one copy");
    let destinations = listed(&fixture, &[], false).destinations;
    let [first, second] = destinations.as_slice() else {
        panic!("two destinations: {destinations:?}");
    };
    assert_eq!((first.id.as_str(), first.divergence), (two.commit.as_str(), None));
    assert_eq!(second.id.as_str(), one.commit);
    crate::divergence::assert_numbered(&open(&fixture), &one, second.divergence);
}

#[test]
fn an_immutable_commit_takes_its_lines_only_with_the_option() {
    let (fixture, one, two) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    fixture.set_tag("v1", &two);
    let access = vcs_jj::Access { ignores_immutable: true, ..crate::access() };
    let mut repo =
        JjRepository::discover_with(fixture.root(), access).expect("the repository opens");
    let request = AbsorbRequest { apply: true, ..AbsorbRequest::default() };
    let absorbed = repo.absorb(&request).expect("the hunks are listed");
    // The default commits are those of `mutable()`, as in jj.
    assert!(!absorbed.rewrite.written);
    let absorbed =
        repo.absorb(&AbsorbRequest { into: Some("all()"), ..request }).expect("the hunks move");
    assert!(absorbed.rewrite.written);
    let destinations: Vec<&str> = absorbed.destinations.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(destinations, [two.commit.as_str(), one.commit.as_str()]);
    assert_eq!(
        fixture.held_in(&fixture.latest(&one), "a.txt"),
        Held::File(b"1\n2\nTHREE\n4\n5\n".to_vec())
    );
    assert_eq!(fixture.held_in(&fixture.latest(&two), "b.txt"), Held::File(b"x\nY\nz\n".to_vec()));
}

#[test]
fn an_immutable_commit_in_into_takes_no_hunk() {
    // The tag makes `one` immutable; `--into` names every commit.
    let (fixture, one, two) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    fixture.set_tag("v1", &one);
    let absorbed = open(&fixture)
        .absorb(&AbsorbRequest { into: Some("all()"), ..AbsorbRequest::default() })
        .expect("the hunks are listed");
    assert_eq!(
        summary(&absorbed),
        [(1, "a.txt", [2, 3, 2, 3], NO_COMMIT.to_owned()), (2, "b.txt", [1, 2, 1, 2], into(&two))]
    );
    let destinations: Vec<&str> = absorbed.destinations.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(destinations, [two.commit.as_str()]);
    let moved = HunkChoice::Move { hunk: 1, rev: one.commit.clone() };
    assert_eq!(
        refusal(open(&fixture).absorb(&AbsorbRequest {
            into: Some("all()"),
            choices: &[moved],
            apply: true,
            ..AbsorbRequest::default()
        })),
        format!("{} is not a mutable ancestor of @ in --into", one.commit)
    );
    let applied = open(&fixture)
        .absorb(&AbsorbRequest { into: Some("all()"), apply: true, ..AbsorbRequest::default() })
        .expect("the hunk into the mutable commit moves");
    assert!(applied.rewrite.written);
    assert_eq!(fixture.held_in(&fixture.latest(&two), "b.txt"), Held::File(b"x\nY\nz\n".to_vec()));
    assert_eq!(
        fixture.held_in(&fixture.latest(&one), "a.txt"),
        Held::File(b"1\n2\n3\n4\n5\n".to_vec())
    );
}

fn refusal(result: Result<Absorbed, VcsError>) -> String {
    match result {
        Err(VcsError::Backend { source, .. }) => {
            match (source.downcast_ref::<JjError>(), source.downcast_ref::<SplitError>()) {
                (Some(error), _) => error.to_string(),
                (_, Some(error)) => error.to_string(),
                _ => format!("not a JjError or a SplitError: {source}"),
            }
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_choice_of_a_missing_hunk_or_a_foreign_commit_is_refused_before_any_write() {
    let (fixture, ..) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    let operations = fixture.operation_count();
    for (choice, message) in [
        (HunkChoice::Keep(3), "no change 3; there are 2"),
        (HunkChoice::Keep(0), "no change 0; there are 2"),
        (
            HunkChoice::Move { hunk: 1, rev: "@".to_owned() },
            "@ is not a mutable ancestor of @ in --into",
        ),
    ] {
        assert_eq!(
            refusal(open(&fixture).absorb(&AbsorbRequest {
                choices: &[choice],
                apply: true,
                ..AbsorbRequest::default()
            })),
            message
        );
    }
    // The snapshot of the edits is the one operation the refusals leave.
    assert_eq!(fixture.operation_count(), operations + 1);
    assert_eq!(
        fixture.held_in(&fixture.working_copy_commit(), "b.txt"),
        Held::File(b"x\nY\nz\n".to_vec())
    );
}

#[test]
fn a_listing_names_the_operation_it_read_and_apply_at_it_takes_its_choices() {
    let (fixture, one, two) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    let listing = listed(&fixture, &[], false);
    assert_eq!(listing.operation, fixture.operation_ids()[0], "the snapshot's operation");
    let applied = open(&fixture)
        .absorb(&AbsorbRequest {
            choices: &[HunkChoice::Keep(2)],
            apply: true,
            listed_at: Some(&listing.listing),
            ..AbsorbRequest::default()
        })
        .expect("the hunks move");
    assert!(applied.rewrite.written);
    assert_eq!(
        fixture.held_in(&fixture.latest(&one), "a.txt"),
        Held::File(b"1\n2\nTHREE\n4\n5\n".to_vec())
    );
    assert_eq!(fixture.held_in(&fixture.latest(&two), "b.txt"), Held::File(b"x\ny\nz\n".to_vec()));
    assert_eq!(
        fixture.held_in(&fixture.working_copy_commit(), "b.txt"),
        Held::File(b"x\nY\nz\n".to_vec())
    );
}

#[test]
fn apply_after_the_repository_moved_past_the_listing_is_refused_before_any_write() {
    let (fixture, one, _) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    let listing = listed(&fixture, &[], false);
    // A new first hunk: the listing's hunk 2 is hunk 3 now.
    std::fs::write(fixture.root().join("a.txt"), b"ONE\n2\nTHREE\n4\n5\n").expect("written");
    let operations = fixture.operation_count();
    let refused = refusal(open(&fixture).absorb(&AbsorbRequest {
        choices: &[HunkChoice::Keep(2)],
        apply: true,
        listed_at: Some(&listing.listing),
        ..AbsorbRequest::default()
    }));
    assert_eq!(
        refused,
        format!(
            "the repository changed since operation {}; list the hunks again",
            &listing.operation[..vcs_jj::SHORT_ID]
        )
    );
    // The snapshot of the edit is the one operation the refusal leaves.
    assert_eq!(fixture.operation_count(), operations + 1);
    assert_eq!(
        fixture.held_in(&fixture.latest(&one), "a.txt"),
        Held::File(b"1\n2\n3\n4\n5\n".to_vec())
    );
}

#[test]
fn apply_with_the_token_of_a_listing_of_other_paths_is_refused_before_any_write() {
    let (fixture, _, two) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    // Change 1 is the a.txt hunk in this listing, and the b.txt hunk in a listing of b.txt.
    let listing = listed(&fixture, &[], false);
    let operations = fixture.operation_count();
    let refused = refusal(open(&fixture).absorb(&AbsorbRequest {
        paths: &[Utf8PathBuf::from("b.txt")],
        apply: true,
        listed_at: Some(&listing.listing),
        ..AbsorbRequest::default()
    }));
    assert_eq!(
        refused,
        format!("the changes differ from listing {}; list the changes again", listing.listing)
    );
    assert_eq!(fixture.operation_count(), operations);
    assert_eq!(fixture.held_in(&fixture.latest(&two), "b.txt"), Held::File(b"x\ny\nz\n".to_vec()));
}

#[test]
fn apply_with_an_operation_in_place_of_a_listing_token_is_refused() {
    let (fixture, ..) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    let listing = listed(&fixture, &[], false);
    let refused = refusal(open(&fixture).absorb(&AbsorbRequest {
        apply: true,
        listed_at: Some(&listing.operation),
        ..AbsorbRequest::default()
    }));
    assert_eq!(
        refused,
        format!("{} is not the token of a listing; list the changes again", listing.operation)
    );
}

#[test]
fn apply_at_an_unknown_operation_is_refused() {
    let (fixture, ..) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    let refused = refusal(open(&fixture).absorb(&AbsorbRequest {
        apply: true,
        listed_at: Some("not-an-op-0011223344556677"),
        ..AbsorbRequest::default()
    }));
    assert!(refused.starts_with("no operation not-an-op: "), "{refused}");
}

/// `one` writes `a.txt` as `first`, `two` on it as `second`; the working copy sits on `two`,
/// checked out to disk, with `now` written over the file.
fn two_commits(first: &[u8], second: &[u8], now: &[u8]) -> (Fixture, Committed, Committed) {
    let fixture = Fixture::new();
    let one = fixture.commit_on(&[], "one", &[("a.txt", first)]);
    let two = fixture.commit_merged(&[&one], "two", &[("a.txt", second)]);
    fixture.check_out(&[&two]);
    fixture.check_out_to_disk();
    std::fs::write(fixture.root().join("a.txt"), now).expect("a.txt is written");
    (fixture, one, two)
}

#[test]
fn an_insertion_where_a_commit_outside_into_starts_stays() {
    // `two` wrote x1 and x2 after `one`'s lines and lies outside --into. In `one`, W
    // would sit where `one`'s file ends: jj's merge into `one` conflicts with `two`'s lines.
    let (fixture, one, _) =
        two_commits(b"a1\na2\na3\n", b"a1\na2\na3\nx1\nx2\n", b"a1\na2\na3\nW\nx1\nx2\n");
    let absorbed = open(&fixture)
        .absorb(&AbsorbRequest { into: Some(&one.commit), apply: true, ..AbsorbRequest::default() })
        .expect("the hunks are listed");
    assert_eq!(summary(&absorbed), [(1, "a.txt", [3, 3, 3, 4], conflicts_in(&one))]);
    assert_eq!(
        fixture.held_in(&fixture.latest(&one), "a.txt"),
        Held::File(b"a1\na2\na3\n".to_vec())
    );
}

#[test]
fn a_change_next_to_lines_a_later_commit_wrote_stays() {
    // `one` wrote a3, `two` the lines after it. Sent into `one`, the change to a3 touches
    // `two`'s insertion, and jj's merge into `one` conflicts.
    let (fixture, one, _) =
        two_commits(b"a1\na2\na3\n", b"a1\na2\na3\nx1\nx2\n", b"a1\na2\nA3\nx1\nx2\n");
    let absorbed = listed(&fixture, &[], true);
    assert_eq!(summary(&absorbed), [(1, "a.txt", [2, 3, 2, 3], conflicts_in(&one))]);
    assert_eq!(
        fixture.held_in(&fixture.latest(&one), "a.txt"),
        Held::File(b"a1\na2\na3\n".to_vec())
    );
}

#[test]
fn a_change_next_to_a_line_a_later_commit_removed_stays() {
    // `two` removed a4, which the annotation cannot see: a3 is `one`'s line, but in `one`'s
    // file a4 follows it, and the change touches `two`'s deletion.
    let (fixture, one, _) = two_commits(b"a1\na2\na3\na4\n", b"a1\na2\na3\n", b"a1\na2\nA3\n");
    assert_eq!(
        summary(&listed(&fixture, &[], false)),
        [(1, "a.txt", [2, 3, 2, 3], conflicts_in(&one))]
    );
    // A change away from `two`'s deletion still goes to `one`.
    std::fs::write(fixture.root().join("a.txt"), b"A1\na2\na3\n").expect("written");
    assert_eq!(summary(&listed(&fixture, &[], false)), [(1, "a.txt", [0, 1, 0, 1], into(&one))]);
}

#[test]
fn a_hunk_that_conflicts_only_beside_another_hunk_into_the_same_commit_stays() {
    // `one` wrote every line `two` keeps; `two` removed c. Each hunk alone merges into `one`
    // cleanly, but both together conflict with `two`'s deletion: the first goes, the
    // second stays.
    let (fixture, one, two) = two_commits(b"a\na\nc\nb\nb\n", b"a\na\nb\nb\n", b"a\nb\na\nb\n");
    let goes = |absorbed: &Absorbed| -> Vec<String> {
        absorbed.hunks.iter().map(|hunk| shown(&hunk.goes)).collect()
    };
    assert_eq!(goes(&listed(&fixture, &[], false)), [into(&one), conflicts_in(&one)]);
    let applied = listed(&fixture, &[], true);
    assert!(applied.rewrite.written, "{:?}", applied.rewrite);
    for commit in [&one, &two] {
        let held = fixture.held_in(&fixture.latest(commit), "a.txt");
        assert!(matches!(held, Held::File(_)), "{}: {held:?}", commit.commit);
    }
    let on_disk = std::fs::read(fixture.root().join("a.txt")).expect("a.txt reads");
    assert_eq!(on_disk, b"a\nb\na\nb\n");
    let left: Vec<usize> = listed(&fixture, &[], false).hunks.iter().map(|h| h.number).collect();
    assert_eq!(left, [1], "the second hunk stays in the working copy");
}

#[test]
fn apply_reports_each_commit_it_moved_hunks_into_with_its_conflicts() {
    let (fixture, one, two) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    let absorbed = listed(&fixture, &[], true);
    let effects: Vec<_> = absorbed
        .rewrite
        .rewritten
        .iter()
        .map(|e| (e.change.id(IdKind::Commit), e.before.len(), e.after.len()))
        .collect();
    assert_eq!(effects, [(short(&one), 0, 0), (short(&two), 0, 0)]);
    // A hunk sent by choice where it conflicts: the report names the commit's conflict.
    let (fixture, one, _) =
        two_commits(b"a1\na2\na3\n", b"a1\na2\na3\nx1\nx2\n", b"a1\na2\nA3\nx1\nx2\n");
    let listing = listed(&fixture, &[], false);
    let moved = open(&fixture)
        .absorb(&AbsorbRequest {
            choices: &[HunkChoice::Move { hunk: 1, rev: one.commit.clone() }],
            apply: true,
            listed_at: Some(&listing.listing),
            ..AbsorbRequest::default()
        })
        .expect("the hunk moves");
    let first = &moved.rewrite.rewritten[0];
    assert_eq!(first.change.id(IdKind::Commit), short(&one));
    assert_eq!((first.before.as_slice(), first.after.as_slice()), (&[][..], &["a.txt".into()][..]));
}

#[test]
fn a_move_to_a_revset_naming_no_commit_is_an_unknown_revision() {
    let (fixture, ..) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    let result = open(&fixture).absorb(&AbsorbRequest {
        choices: &[HunkChoice::Move { hunk: 1, rev: "none()".to_owned() }],
        ..AbsorbRequest::default()
    });
    assert!(
        matches!(&result, Err(VcsError::UnknownRevision(rev)) if rev == "none()"),
        "{result:?}"
    );
}

/// A request that writes `choices`, with `commits` as the new commits, at the operation
/// `listed_at`.
fn written<'a>(
    choices: &'a [HunkChoice],
    commits: &'a [String],
    listed_at: &'a str,
) -> AbsorbRequest<'a> {
    AbsorbRequest {
        choices,
        commits,
        apply: true,
        listed_at: Some(listed_at),
        ..AbsorbRequest::default()
    }
}

#[test]
fn a_new_path_is_listed_in_path_order_and_stays_as_a_whole_path() {
    let (fixture, one, two) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    std::fs::write(fixture.root().join("aa.txt"), b"new\n").expect("aa.txt is written");
    let absorbed = listed(&fixture, &[], false);
    assert_eq!(
        kinds(&absorbed),
        [
            (1, "a.txt", ChangeKind::Hunk, into(&one)),
            (2, "aa.txt", ChangeKind::Added, WHOLE_PATH.to_owned()),
            (3, "b.txt", ChangeKind::Hunk, into(&two)),
        ]
    );
    let added = &absorbed.hunks[1];
    assert_eq!((added.left.clone(), added.right.clone()), (None, None));
    assert_eq!(absorbed.commits, []);
}

/// The commit IDs of the destinations that take each change, for each whole path.
fn fits(absorbed: &Absorbed) -> Vec<(usize, Vec<String>)> {
    absorbed
        .hunks
        .iter()
        .filter_map(|hunk| {
            let fits = hunk.fits.as_ref()?;
            Some((hunk.number, fits.iter().map(|c| c.id(IdKind::Commit).to_owned()).collect()))
        })
        .collect()
}

#[test]
fn a_moved_new_file_goes_into_the_chosen_commit_and_leaves_at() {
    let (fixture, one, two) = stack(b"1\n2\n3\n4\n5\n", b"x\ny\nz\n");
    std::fs::write(fixture.root().join("aa.txt"), b"new\n").expect("aa.txt is written");
    let listing = listed(&fixture, &[], false);
    assert_eq!(kinds(&listing), [(1, "aa.txt", ChangeKind::Added, WHOLE_PATH.to_owned())]);
    // No commit between `one` and @ holds aa.txt, so both take it.
    assert_eq!(fits(&listing), [(1, vec![into(&two), into(&one)])]);
    let moved = [HunkChoice::Move { hunk: 1, rev: one.commit.clone() }];
    let applied =
        open(&fixture).absorb(&written(&moved, &[], &listing.listing)).expect("it is written");
    assert_eq!(kinds(&applied), [(1, "aa.txt", ChangeKind::Added, into(&one))]);
    let one = fixture.latest(&one);
    assert_eq!(fixture.held_in(&one, "aa.txt"), Held::File(b"new\n".to_vec()));
    assert_eq!(fixture.held_in(&fixture.latest(&two), "aa.txt"), Held::File(b"new\n".to_vec()));
    assert_eq!(kinds(&listed(&fixture, &[], false)), []);
}

#[test]
fn a_moved_mode_change_goes_into_the_chosen_commit_with_the_hunk_that_goes_there() {
    let fixture = Fixture::new();
    let base = fixture.commit_entries_on(&[], "base", &[("run.sh", Entry::File(b"echo\n"))]);
    let wc = fixture.commit_over(
        &[&base],
        "work",
        &[("run.sh", Some(Entry::Executable(b"echo begin\n")))],
    );
    fixture.edit(&wc);
    fixture.check_out_to_disk();
    let listing = listed(&fixture, &[], false);
    assert_eq!(
        kinds(&listing),
        [
            (1, "run.sh", ChangeKind::Hunk, into(&base)),
            (2, "run.sh", ChangeKind::Mode, WHOLE_PATH.to_owned()),
        ]
    );
    assert_eq!(fits(&listing), [(2, vec![into(&base)])]);
    let moved = [HunkChoice::Move { hunk: 2, rev: base.commit.clone() }];
    open(&fixture).absorb(&written(&moved, &[], &listing.listing)).expect("it is written");
    assert_eq!(
        fixture.tree_entries(&fixture.latest(&base)).into_iter().collect::<Vec<_>>(),
        [("run.sh".to_owned(), Stored::Executable("echo begin\n".to_owned()))]
    );
    assert_eq!(kinds(&listed(&fixture, &[], false)), []);
}

#[test]
fn a_mode_change_moved_alone_keeps_the_text_of_the_commit() {
    // The hunk stays in @: only the executable bit goes into `base`.
    let fixture = Fixture::new();
    let base = fixture.commit_entries_on(&[], "base", &[("run.sh", Entry::File(b"echo\n"))]);
    let wc = fixture.commit_over(
        &[&base],
        "work",
        &[("run.sh", Some(Entry::Executable(b"echo begin\n")))],
    );
    fixture.edit(&wc);
    fixture.check_out_to_disk();
    let listing = listed(&fixture, &[], false);
    let choices = [HunkChoice::Keep(1), HunkChoice::Move { hunk: 2, rev: base.commit.clone() }];
    open(&fixture).absorb(&written(&choices, &[], &listing.listing)).expect("it is written");
    assert_eq!(
        fixture.tree_entries(&fixture.latest(&base)).into_iter().collect::<Vec<_>>(),
        [("run.sh".to_owned(), Stored::Executable("echo\n".to_owned()))]
    );
    assert_eq!(
        kinds(&listed(&fixture, &[], false)),
        [(1, "run.sh", ChangeKind::Hunk, into(&fixture.latest(&base)))]
    );
}

#[test]
fn a_whole_path_goes_only_into_a_commit_after_the_last_commit_that_changes_it() {
    // `base` adds aa.txt and `mid` deletes it; @ adds it again. Only `mid` and the commits
    // after it take the new file: in `base`, the deletion in `mid` would conflict.
    let fixture = Fixture::new();
    let base = fixture.commit_entries_on(
        &[],
        "base",
        &[("aa.txt", Entry::File(b"old\n")), ("run.sh", Entry::File(b"echo\n"))],
    );
    let mid = fixture.commit_over(
        &[&base],
        "mid",
        &[("aa.txt", None), ("run.sh", Some(Entry::Executable(b"echo\n")))],
    );
    let wc = fixture.commit_over(
        &[&mid],
        "work",
        &[("aa.txt", Some(Entry::File(b"new\n"))), ("run.sh", Some(Entry::File(b"echo\n")))],
    );
    fixture.edit(&wc);
    fixture.check_out_to_disk();
    let listing = listed(&fixture, &[], false);
    assert_eq!(
        kinds(&listing),
        [
            (1, "aa.txt", ChangeKind::Added, WHOLE_PATH.to_owned()),
            (2, "run.sh", ChangeKind::Mode, WHOLE_PATH.to_owned()),
        ]
    );
    assert_eq!(fits(&listing), [(1, vec![into(&mid)]), (2, vec![into(&mid)])]);
    let tree_before = fixture.tree_entries(&base);
    for change in [1, 2] {
        let moved = [HunkChoice::Move { hunk: change, rev: base.commit.clone() }];
        assert_eq!(
            refusal(open(&fixture).absorb(&written(&moved, &[], &listing.listing))),
            format!(
                "change {change} would conflict in {}, which changes its path later",
                &mid.change_id[..vcs_jj::SHORT_ID]
            )
        );
    }
    assert_eq!(fixture.tree_entries(&fixture.latest(&base)), tree_before);
}

#[test]
fn a_whole_path_goes_only_into_a_commit_after_the_last_commit_that_changes_a_parent_path() {
    // `base` adds the file `dir` and `mid` deletes it; @ adds `dir/new`. In `base`, the
    // directory would sit on the file `dir`.
    let fixture = Fixture::new();
    let base = fixture.commit_entries_on(&[], "base", &[("dir", Entry::File(b"file\n"))]);
    let mid = fixture.commit_over(&[&base], "mid", &[("dir", None)]);
    let wc = fixture.commit_over(&[&mid], "work", &[("dir/new", Some(Entry::File(b"new\n")))]);
    fixture.edit(&wc);
    fixture.check_out_to_disk();
    let listing = listed(&fixture, &[], false);
    assert_eq!(kinds(&listing), [(1, "dir/new", ChangeKind::Added, WHOLE_PATH.to_owned())]);
    assert_eq!(fits(&listing), [(1, vec![into(&mid)])]);
    let tree_before = fixture.tree_entries(&base);
    let moved = [HunkChoice::Move { hunk: 1, rev: base.commit.clone() }];
    assert_eq!(
        refusal(open(&fixture).absorb(&written(&moved, &[], &listing.listing))),
        format!(
            "change 1 would conflict in {}, which changes its path later",
            &mid.change_id[..vcs_jj::SHORT_ID]
        )
    );
    assert_eq!(fixture.tree_entries(&fixture.latest(&base)), tree_before);
}

#[test]
fn a_later_change_to_another_file_in_the_directory_leaves_a_whole_path_free() {
    let fixture = Fixture::new();
    let base = fixture.commit_entries_on(&[], "base", &[("dir/a", Entry::File(b"a\n"))]);
    let mid = fixture.commit_over(&[&base], "mid", &[("dir/a", Some(Entry::File(b"A\n")))]);
    let wc = fixture.commit_over(&[&mid], "work", &[("dir/new", Some(Entry::File(b"new\n")))]);
    fixture.edit(&wc);
    fixture.check_out_to_disk();
    assert_eq!(fits(&listed(&fixture, &[], false)), [(1, vec![into(&mid), into(&base)])]);
}

#[test]
fn an_existing_commit_cannot_take_a_file_without_the_deletion_of_the_directory_it_replaces() {
    // `base` adds `dir/file`. @ deletes it, a hunk that `base` wrote, and adds the file `dir`
    // in its place, a whole path.
    let fixture = Fixture::new();
    let base = fixture.commit_entries_on(&[], "base", &[("dir/file", Entry::File(b"old\n"))]);
    let wc = fixture.commit_over(
        &[&base],
        "work",
        &[("dir/file", None), ("dir", Some(Entry::File(b"new\n")))],
    );
    fixture.edit(&wc);
    fixture.check_out_to_disk();
    let listing = listed(&fixture, &[], false);
    assert_eq!(
        kinds(&listing),
        [
            (1, "dir", ChangeKind::Added, WHOLE_PATH.to_owned()),
            (2, "dir/file", ChangeKind::Hunk, into(&base)),
        ]
    );
    assert_eq!(fits(&listing), [(1, vec![into(&base)])]);
    let before = fixture.working_copy_id();
    let operations = fixture.operation_count();
    let file_alone = [HunkChoice::Move { hunk: 1, rev: base.commit.clone() }, HunkChoice::Keep(2)];
    assert_eq!(
        refusal(open(&fixture).absorb(&written(&file_alone, &[], &listing.listing))),
        "dir/file would change too: move a file and the directory that replaces it together"
    );
    assert_eq!(fixture.working_copy_id(), before);
    assert_eq!(fixture.operation_count(), operations);
    // The file and the deletion go into `base` together.
    let both = [HunkChoice::Move { hunk: 1, rev: base.commit.clone() }];
    open(&fixture)
        .absorb(&written(&both, &[], &listing.listing))
        .expect("the replacement is written");
    assert_eq!(
        fixture.tree_entries(&fixture.latest(&base)).into_iter().collect::<Vec<_>>(),
        [("dir".to_owned(), Stored::File("new\n".to_owned()))]
    );
    assert_eq!(kinds(&listed(&fixture, &[], false)), []);
}

#[test]
fn hunks_go_into_existing_and_new_commits_in_one_operation() {
    // Hunk 1 of a.txt goes into `one`, which wrote it. Hunk 2 of a.txt, the new file and
    // the hunk of b.txt go into a new commit on `two`; @ goes on the new commit.
    let (fixture, one, two) = stack(b"1\n2\nTHREE\n4\nFIVE\n", b"x\nY\nz\n");
    std::fs::write(fixture.root().join("aa.txt"), b"new\n").expect("aa.txt is written");
    let wc_before = fixture.working_copy_commit();
    let listing = listed(&fixture, &[], false);
    assert_eq!(
        kinds(&listing),
        [
            (1, "a.txt", ChangeKind::Hunk, into(&one)),
            (2, "a.txt", ChangeKind::Hunk, into(&one)),
            (3, "aa.txt", ChangeKind::Added, WHOLE_PATH.to_owned()),
            (4, "b.txt", ChangeKind::Hunk, into(&two)),
        ]
    );
    let choices = [
        HunkChoice::New { hunk: 2, commit: 1 },
        HunkChoice::New { hunk: 3, commit: 1 },
        HunkChoice::New { hunk: 4, commit: 1 },
    ];
    let commits = ["first".to_owned()];
    let applied = open(&fixture)
        .absorb(&written(&choices, &commits, &listing.listing))
        .expect("the hunks are written");
    assert_eq!(
        kinds(&applied)[1..],
        [
            (2, "a.txt", ChangeKind::Hunk, format!("{NEW} 1")),
            (3, "aa.txt", ChangeKind::Added, format!("{NEW} 1")),
            (4, "b.txt", ChangeKind::Hunk, format!("{NEW} 1")),
        ]
    );
    assert_eq!(
        fixture.held_in(&fixture.latest(&one), "a.txt"),
        Held::File(b"1\n2\nTHREE\n4\n5\n".to_vec())
    );
    assert_eq!(fixture.held_in(&fixture.latest(&two), "b.txt"), Held::File(b"x\ny\nz\n".to_vec()));
    let first = fixture
        .visible_commits()
        .into_iter()
        .find(|v| v.description == "first")
        .expect("the new commit");
    assert_eq!(first.parents, [fixture.latest(&two).commit]);
    assert_eq!(
        fixture.held_in(&first.commit, "a.txt"),
        Held::File(b"1\n2\nTHREE\n4\nFIVE\n".to_vec())
    );
    assert_eq!(fixture.held_in(&first.commit, "aa.txt"), Held::File(b"new\n".to_vec()));
    assert_eq!(fixture.held_in(&first.commit, "b.txt"), Held::File(b"x\nY\nz\n".to_vec()));
    let wc = fixture.working_copy_commit();
    assert_eq!(wc.change_id, wc_before.change_id);
    assert_eq!(fixture.parents_of(&wc), std::slice::from_ref(&first.commit.commit));
    assert_eq!(fixture.held_in(&wc, "a.txt"), Held::File(b"1\n2\nTHREE\n4\nFIVE\n".to_vec()));
    assert_eq!(applied.commits.len(), 1);
    assert_eq!(applied.commits[0].summary.as_deref(), Some("first"));
    assert_eq!(fixture.operations()[0].description, "absorb in triad");
}

#[test]
fn choices_of_new_commits_that_name_nothing_are_refused_before_any_write() {
    let (fixture, ..) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    let listing = listed(&fixture, &[], false);
    let one = ["one".to_owned()];
    let before = fixture.working_copy_id();
    let to_two = [HunkChoice::New { hunk: 1, commit: 2 }];
    assert_eq!(
        refusal(open(&fixture).absorb(&written(&to_two, &one, &listing.listing))),
        "no commit 2; there are 1"
    );
    assert_eq!(
        refusal(open(&fixture).absorb(&written(&[], &one, &listing.listing))),
        "commit 1 takes no change"
    );
    assert_eq!(fixture.working_copy_id(), before);
}

#[test]
fn a_new_commit_cannot_take_a_directory_without_the_deletion_of_the_file_it_replaces() {
    // @ deletes the file `node`, a hunk that `base` wrote, and adds `node/child` in its place,
    // a whole path.
    let fixture = Fixture::new();
    let base = fixture.commit_entries_on(&[], "base", &[("node", Entry::File(b"file\n"))]);
    let wc = fixture.commit_over(
        &[&base],
        "work",
        &[("node", None), ("node/child", Some(Entry::File(b"child\n")))],
    );
    fixture.edit(&wc);
    fixture.check_out_to_disk();
    let listing = listed(&fixture, &[], false);
    assert_eq!(
        kinds(&listing),
        [
            (1, "node", ChangeKind::Hunk, into(&base)),
            (2, "node/child", ChangeKind::Added, WHOLE_PATH.to_owned()),
        ]
    );
    let commits = ["child".to_owned()];
    let before = fixture.working_copy_id();
    let operations = fixture.operation_count();
    let child_alone = [HunkChoice::Keep(1), HunkChoice::New { hunk: 2, commit: 1 }];
    assert_eq!(
        refusal(open(&fixture).absorb(&written(&child_alone, &commits, &listing.listing))),
        "node would change too: move a file and the directory that replaces it together"
    );
    assert_eq!(fixture.working_copy_id(), before);
    assert_eq!(fixture.operation_count(), operations);
    // The deletion and the directory go into a new commit together.
    let both = [HunkChoice::New { hunk: 1, commit: 1 }, HunkChoice::New { hunk: 2, commit: 1 }];
    open(&fixture)
        .absorb(&written(&both, &commits, &listing.listing))
        .expect("the replacement is written");
    let child = fixture
        .visible_commits()
        .into_iter()
        .find(|v| v.description == "child")
        .expect("the new commit");
    assert_eq!(fixture.tree_entries(&child.commit).keys().collect::<Vec<_>>(), ["node/child"]);
}

#[test]
fn a_directory_cannot_go_on_a_file_that_keeps_some_of_its_lines() {
    // @ deletes the three lines of `node`, one hunk, and adds `node/child` in its place.
    let fixture = Fixture::new();
    let base = fixture.commit_entries_on(&[], "base", &[("node", Entry::File(b"1\n2\n3\n"))]);
    let wc = fixture.commit_over(
        &[&base],
        "work",
        &[("node", None), ("node/child", Some(Entry::File(b"child\n")))],
    );
    fixture.edit(&wc);
    fixture.check_out_to_disk();
    let listing = listed(&fixture, &[], false);
    let commits = ["one".to_owned(), "two".to_owned()];
    let before = fixture.working_copy_id();
    let operations = fixture.operation_count();
    // Commit 1 takes line 1 of `node`, so commit 2 holds `node` with lines 2 and 3.
    let first_line = [LineTo { change: 1, side: LineSide::Removed, lines: 0..1, commit: 1 }];
    let choices = [HunkChoice::Keep(1), HunkChoice::New { hunk: 2, commit: 2 }];
    let request =
        AbsorbRequest { lines: &first_line, ..written(&choices, &commits, &listing.listing) };
    assert_eq!(
        refusal(open(&fixture).absorb(&request)),
        "node would change too: move a file and the directory that replaces it together"
    );
    assert_eq!(fixture.working_copy_id(), before);
    assert_eq!(fixture.operation_count(), operations);
    // With all three lines in commit 1, commit 2 takes the directory.
    let all_lines = [LineTo { change: 1, side: LineSide::Removed, lines: 0..3, commit: 1 }];
    let request =
        AbsorbRequest { lines: &all_lines, ..written(&choices, &commits, &listing.listing) };
    open(&fixture).absorb(&request).expect("the replacement is written");
    assert_eq!(fixture.tree_entries(&described(&fixture, "one")).len(), 0);
    let two = fixture.tree_entries(&described(&fixture, "two"));
    assert_eq!(two.keys().collect::<Vec<_>>(), ["node/child"]);
}

#[test]
fn a_new_commit_takes_the_deletion_of_a_file_without_the_directory_in_its_place() {
    let fixture = Fixture::new();
    let base = fixture.commit_entries_on(&[], "base", &[("node", Entry::File(b"file\n"))]);
    let wc = fixture.commit_over(
        &[&base],
        "work",
        &[("node", None), ("node/child", Some(Entry::File(b"child\n")))],
    );
    fixture.edit(&wc);
    fixture.check_out_to_disk();
    let listing = listed(&fixture, &[], false);
    let commits = ["gone".to_owned()];
    let deletion = [HunkChoice::New { hunk: 1, commit: 1 }];
    open(&fixture)
        .absorb(&written(&deletion, &commits, &listing.listing))
        .expect("the deletion is written");
    let gone =
        fixture.visible_commits().into_iter().find(|v| v.description == "gone").expect("written");
    assert_eq!(fixture.held_in(&gone.commit, "node"), Held::Absent);
    assert_eq!(fixture.held_in(&gone.commit, "node/child"), Held::Absent);
    let wc = fixture.working_copy_commit();
    assert_eq!(fixture.held_in(&wc, "node/child"), Held::File(b"child\n".to_vec()));
}

#[test]
fn a_forced_move_and_a_new_commit_share_a_file() {
    // A and C come from `one`; `two` wrote B between them. A would conflict in `one`, but
    // --move forces it there. C goes into a new commit, which holds the whole file of @.
    let (fixture, one, two) = two_commits(b"a\nb\nc\n", b"a\nB\nc\n", b"A\nB\nC\n");
    let listing = listed(&fixture, &[], false);
    assert_eq!(summary(&listing)[0].3, conflicts_in(&one));
    let choices = [
        HunkChoice::Move { hunk: 1, rev: one.commit.clone() },
        HunkChoice::New { hunk: 2, commit: 1 },
    ];
    let commits = ["first".to_owned()];
    open(&fixture)
        .absorb(&written(&choices, &commits, &listing.listing))
        .expect("the hunks are written");
    assert_eq!(fixture.held_in(&fixture.latest(&two), "a.txt"), Held::File(b"A\nB\nc\n".to_vec()));
    let first = fixture
        .visible_commits()
        .into_iter()
        .find(|v| v.description == "first")
        .expect("the new commit");
    assert_eq!(fixture.held_in(&first.commit, "a.txt"), Held::File(b"A\nB\nC\n".to_vec()));
    let wc = fixture.working_copy_commit();
    assert_eq!(fixture.held_in(&wc, "a.txt"), Held::File(b"A\nB\nC\n".to_vec()));
}

#[test]
fn each_new_commit_takes_its_changes_and_those_of_the_commits_before_it() {
    let fixture = Fixture::new();
    let base = fixture.commit_entries_on(
        &[],
        "base",
        &[
            ("a.txt", Entry::File(b"1\n2\n3\n")),
            ("gone.txt", Entry::File(b"old\n")),
            ("run.sh", Entry::File(b"echo\n")),
        ],
    );
    let wc = fixture.commit_over(
        &[&base],
        "work",
        &[
            ("a.txt", Some(Entry::File(b"1\nTWO\n3\n"))),
            ("gone.txt", None),
            ("run.sh", Some(Entry::Executable(b"echo begin\n"))),
        ],
    );
    fixture.edit(&wc);
    fixture.check_out_to_disk();
    let tree_before = fixture.tree_entries(&wc);
    let listing = listed(&fixture, &[], false);
    assert_eq!(
        kinds(&listing),
        [
            (1, "a.txt", ChangeKind::Hunk, into(&base)),
            (2, "gone.txt", ChangeKind::Hunk, into(&base)),
            (3, "run.sh", ChangeKind::Hunk, into(&base)),
            (4, "run.sh", ChangeKind::Mode, WHOLE_PATH.to_owned()),
        ]
    );
    let choices = [
        HunkChoice::New { hunk: 2, commit: 1 },
        HunkChoice::New { hunk: 3, commit: 2 },
        HunkChoice::New { hunk: 4, commit: 1 },
    ];
    let commits = ["first".to_owned(), "second".to_owned()];
    let applied = open(&fixture)
        .absorb(&written(&choices, &commits, &listing.listing))
        .expect("the changes are written");
    let summaries: Vec<Option<&str>> =
        applied.commits.iter().map(|c| c.summary.as_deref()).collect();
    assert_eq!(summaries, [Some("first"), Some("second")]);
    let base = fixture.latest(&base);
    let entries = |commit: &Committed| -> Vec<(String, Stored)> {
        fixture.tree_entries(commit).into_iter().collect()
    };
    let file = |path: &str, text: &str| (path.to_owned(), Stored::File(text.to_owned()));
    let executable =
        |path: &str, text: &str| (path.to_owned(), Stored::Executable(text.to_owned()));
    assert_eq!(
        entries(&base),
        [file("a.txt", "1\nTWO\n3\n"), file("gone.txt", "old\n"), file("run.sh", "echo\n")]
    );
    let visible = fixture.visible_commits();
    let named =
        |name: &str| visible.iter().find(|v| v.description == name).expect("a new commit").clone();
    let (first, second) = (named("first"), named("second"));
    assert_eq!(first.parents, std::slice::from_ref(&base.commit));
    assert_eq!(
        entries(&first.commit),
        [file("a.txt", "1\nTWO\n3\n"), executable("run.sh", "echo\n")]
    );
    assert_eq!(second.parents, std::slice::from_ref(&first.commit.commit));
    assert_eq!(
        entries(&second.commit),
        [file("a.txt", "1\nTWO\n3\n"), executable("run.sh", "echo begin\n")]
    );
    let wc = fixture.working_copy_commit();
    assert_eq!(fixture.parents_of(&wc), std::slice::from_ref(&second.commit.commit));
    assert_eq!(fixture.tree_entries(&wc), tree_before);
}

/// `a.txt` with its line 2 replaced by `A` and `B`: one hunk that `one` wrote, lines 1..2 of
/// the parents' file and 1..3 of `@`'s, from 0.
const TWO_LINES: &[u8] = b"1\nA\nB\n3\n4\n5\n";

fn added(lines: std::ops::Range<usize>, commit: usize) -> LineTo {
    LineTo { change: 1, side: LineSide::Added, lines, commit }
}

/// The visible commit described `description`.
fn described(fixture: &Fixture, description: &str) -> Committed {
    fixture
        .visible_commits()
        .into_iter()
        .find(|v| v.description == description)
        .expect("the new commit")
        .commit
}

#[test]
fn lines_of_a_kept_hunk_go_into_a_new_commit() {
    let (fixture, one, _) = stack(TWO_LINES, b"x\ny\nz\n");
    let operation = listed(&fixture, &[], false).listing;
    let commits = ["just A".to_owned()];
    let lines = [added(1..2, 1)];
    let request =
        AbsorbRequest { lines: &lines, ..written(&[HunkChoice::Keep(1)], &commits, &operation) };
    let applied = open(&fixture).absorb(&request).expect("the lines are written");
    assert_eq!(applied.hunks[0].lines, lines);
    let first = described(&fixture, "just A");
    assert_eq!(fixture.held_in(&first, "a.txt"), Held::File(b"1\n2\nA\n3\n4\n5\n".to_vec()));
    assert_eq!(
        fixture.held_in(&fixture.latest(&one), "a.txt"),
        Held::File(b"1\n2\n3\n4\n5\n".to_vec())
    );
    assert_eq!(
        fixture.held_in(&fixture.working_copy_commit(), "a.txt"),
        Held::File(TWO_LINES.to_vec())
    );
}

#[test]
fn lines_go_into_a_new_commit_below_the_one_their_hunk_goes_into() {
    let (fixture, ..) = stack(TWO_LINES, b"x\ny\nz\n");
    let operation = listed(&fixture, &[], false).listing;
    let commits = ["just B".to_owned(), "the rest".to_owned()];
    let lines = [added(2..3, 1)];
    let choices = [HunkChoice::New { hunk: 1, commit: 2 }];
    let request = AbsorbRequest { lines: &lines, ..written(&choices, &commits, &operation) };
    open(&fixture).absorb(&request).expect("the lines are written");
    let first = described(&fixture, "just B");
    assert_eq!(fixture.held_in(&first, "a.txt"), Held::File(b"1\n2\nB\n3\n4\n5\n".to_vec()));
    let second = described(&fixture, "the rest");
    assert_eq!(fixture.held_in(&second, "a.txt"), Held::File(TWO_LINES.to_vec()));
}

#[test]
fn line_choices_of_a_hunk_that_goes_into_an_existing_commit_are_refused() {
    let (fixture, ..) = stack(TWO_LINES, b"x\ny\nz\n");
    std::fs::write(fixture.root().join("aa.txt"), b"new\n").expect("aa.txt is written");
    let operation = listed(&fixture, &[], false).listing;
    let before = fixture.working_copy_commit().commit;
    let commits = ["one".to_owned()];
    let refuse = |choices: &[HunkChoice], lines: &[LineTo]| {
        let request = AbsorbRequest { lines, ..written(choices, &commits, &operation) };
        refusal(open(&fixture).absorb(&request))
    };
    assert_eq!(
        refuse(&[], &[added(1..2, 1)]),
        "change 1: a hunk with line choices can only stay or go into a new commit"
    );
    let keep = [HunkChoice::Keep(1)];
    assert_eq!(
        refuse(&keep, &[LineTo { change: 2, ..added(0..1, 1) }]),
        "change 2 is not a hunk; only a hunk has lines"
    );
    assert_eq!(refuse(&keep, &[added(3..4, 1)]), "change 1 holds no added line 4");
    assert_eq!(refuse(&keep, &[added(1..2, 2)]), "no commit 2; there are 1");
    assert_eq!(refuse(&keep, &[]), "commit 1 takes no change");
    assert_eq!(fixture.working_copy_commit().commit, before);
}

#[test]
fn in_parallel_each_new_commit_takes_only_its_changes_and_at_keeps_the_rest() {
    // Hunk 1 of a.txt goes into `one`, which wrote it. Hunk 2 of a.txt goes into new commit
    // 1 and the hunk of b.txt into new commit 2, each on the parent of @.
    let (fixture, one, two) = stack(b"1\n2\nTHREE\n4\nFIVE\n", b"x\nY\nz\n");
    let wc_before = fixture.working_copy_commit();
    let listing = listed(&fixture, &[], false);
    let choices = [HunkChoice::New { hunk: 2, commit: 1 }, HunkChoice::New { hunk: 3, commit: 2 }];
    let commits = ["first".to_owned(), "second".to_owned()];
    let request = AbsorbRequest {
        placement: Placement::Parallel,
        ..written(&choices, &commits, &listing.listing)
    };
    let applied = open(&fixture).absorb(&request).expect("the hunks are written");
    assert_eq!(applied.commits.len(), 2);
    let two = fixture.latest(&two);
    assert_eq!(
        fixture.held_in(&fixture.latest(&one), "a.txt"),
        Held::File(b"1\n2\nTHREE\n4\n5\n".to_vec())
    );
    let (first, second) = (described(&fixture, "first"), described(&fixture, "second"));
    for commit in [&first, &second] {
        assert_eq!(fixture.parents_of(commit), std::slice::from_ref(&two.commit));
    }
    assert_eq!(fixture.held_in(&first, "a.txt"), Held::File(b"1\n2\nTHREE\n4\nFIVE\n".to_vec()));
    assert_eq!(fixture.held_in(&first, "b.txt"), Held::File(b"x\ny\nz\n".to_vec()));
    assert_eq!(fixture.held_in(&second, "a.txt"), Held::File(b"1\n2\nTHREE\n4\n5\n".to_vec()));
    assert_eq!(fixture.held_in(&second, "b.txt"), Held::File(b"x\nY\nz\n".to_vec()));
    let wc = fixture.working_copy_commit();
    assert_eq!(wc.change_id, wc_before.change_id);
    assert_eq!(fixture.parents_of(&wc), std::slice::from_ref(&two.commit));
    assert_eq!(fixture.held_in(&wc, "a.txt"), Held::File(b"1\n2\nTHREE\n4\n5\n".to_vec()));
    assert_eq!(fixture.held_in(&wc, "b.txt"), Held::File(b"x\ny\nz\n".to_vec()));
    let on_disk = std::fs::read(fixture.root().join("b.txt")).expect("b.txt reads");
    assert_eq!(on_disk, b"x\ny\nz\n");
}

#[test]
fn in_parallel_lines_of_a_kept_hunk_go_into_a_new_commit_and_the_rest_stays() {
    let (fixture, one, two) = stack(TWO_LINES, b"x\ny\nz\n");
    let operation = listed(&fixture, &[], false).listing;
    let commits = ["just A".to_owned()];
    let lines = [added(1..2, 1)];
    let request = AbsorbRequest {
        lines: &lines,
        placement: Placement::Parallel,
        ..written(&[HunkChoice::Keep(1)], &commits, &operation)
    };
    open(&fixture).absorb(&request).expect("the lines are written");
    let first = described(&fixture, "just A");
    assert_eq!(fixture.parents_of(&first), std::slice::from_ref(&fixture.latest(&two).commit));
    assert_eq!(fixture.held_in(&first, "a.txt"), Held::File(b"1\n2\nA\n3\n4\n5\n".to_vec()));
    assert_eq!(
        fixture.held_in(&fixture.latest(&one), "a.txt"),
        Held::File(b"1\n2\n3\n4\n5\n".to_vec())
    );
    assert_eq!(
        fixture.held_in(&fixture.working_copy_commit(), "a.txt"),
        // @ keeps the rest of the hunk: line 2 removed and B added.
        Held::File(b"1\nB\n3\n4\n5\n".to_vec())
    );
}

#[test]
fn in_parallel_absorb_refuses_a_working_copy_with_children() {
    let (fixture, ..) = stack(b"1\n2\nTHREE\n4\n5\n", b"x\nY\nz\n");
    let wc = fixture.working_copy_commit();
    fixture.commit_over(&[&wc], "child", &[]);
    fixture.edit(&wc);
    let listing = listed(&fixture, &[], false);
    assert!(listing.has_children);
    // The listing's snapshot rebases the child; the refusal then writes nothing.
    let held = fixture.visible_commits();
    let choices = [HunkChoice::New { hunk: 2, commit: 1 }];
    let commits = ["first".to_owned()];
    let request = AbsorbRequest {
        placement: Placement::Parallel,
        ..written(&choices, &commits, &listing.listing)
    };
    assert_eq!(
        refusal(open(&fixture).absorb(&request)),
        "@ has children; --parallel splits only a commit without children"
    );
    assert_eq!(fixture.visible_commits(), held);
    // In a chain, @ keeps its children on it.
    let chained = AbsorbRequest { placement: Placement::UnderWorkingCopy, ..request };
    open(&fixture).absorb(&chained).expect("the chain is written");
}

/// `one` writes `a.txt`, and `fix` on it changes line 2 of `a.txt`. The working copy sits on
/// `fix` and adds `b.txt`.
fn fix_under_at(description: &str) -> (Fixture, Committed, Committed) {
    let fixture = Fixture::new();
    let one = fixture.commit_on(&[], "one", &[("a.txt", b"1\n2\n3\n")]);
    let fix = fixture.commit_merged(&[&one], description, &[("a.txt", b"1\nTWO\n3\n")]);
    fixture.check_out(&[&fix]);
    fixture.check_out_to_disk();
    std::fs::write(fixture.root().join("b.txt"), b"new\n").expect("b.txt is written");
    (fixture, one, fix)
}

fn from(fixture: &Fixture, source: &Committed, apply: bool) -> Absorbed {
    open(fixture)
        .absorb(&AbsorbRequest { from: Some(&source.change_id), apply, ..AbsorbRequest::default() })
        .expect("the hunks of the source are listed")
}

#[test]
fn a_divergent_source_has_the_number_of_its_copy() {
    let (fixture, one, fix) = fix_under_at("fix");
    assert_eq!(from(&fixture, &fix, false).divergence, None);
    fixture.divergent_copy(&fix, &[&one], "fix copy");
    let mut repo = open(&fixture);
    let absorbed = repo
        .absorb(&AbsorbRequest { from: Some(&fix.commit), ..AbsorbRequest::default() })
        .expect("the hunks of the source are listed");
    crate::divergence::assert_numbered(&repo, &fix, absorbed.divergence);
    let split = repo
        .split(&SplitRequest {
            rev: Some(&fix.commit),
            paths: &[],
            commits: &[],
            to: &[],
            lines: &[],
            placement: Placement::UnderWorkingCopy,
            apply: false,
            listed_at: None,
        })
        .expect("the changes of the source are listed");
    crate::divergence::assert_numbered(&repo, &fix, split.divergence);
}

#[test]
fn from_absorbs_the_changes_of_another_commit_and_rebases_at() {
    let (fixture, one, fix) = fix_under_at("fix");
    let listing = from(&fixture, &fix, false);
    assert!(!listing.working_copy, "the source is not @");
    // The new file of @ is not a change of `fix`.
    assert_eq!(summary(&listing), [(1, "a.txt", [1, 2, 1, 2], into(&one))]);
    assert_eq!(listing.hunks.len(), 1);
    let parents: Vec<&str> = listing.parents.iter().map(|p| p.id(IdKind::Commit)).collect();
    assert_eq!(parents, [short(&one)]);
    let written = from(&fixture, &fix, true);
    let one = fixture.latest(&one);
    assert_eq!(fixture.held_in(&one, "a.txt"), Held::File(b"1\nTWO\n3\n".to_vec()));
    // `fix` has a description, so it stays, empty, on the rewritten `one`.
    let fix = fixture.latest(&fix);
    assert_eq!(
        written.rewrite.latest.as_ref().map(vcs::CommitId::as_str),
        Some(fix.commit.as_str())
    );
    assert_eq!(fixture.parents_of(&fix), std::slice::from_ref(&one.commit));
    assert_eq!(fixture.held_in(&fix, "a.txt"), Held::File(b"1\nTWO\n3\n".to_vec()));
    let at = fixture.working_copy_commit();
    assert_eq!(fixture.parents_of(&at), [fix.commit]);
    assert_eq!(fixture.held_in(&at, "b.txt"), Held::File(b"new\n".to_vec()));
}

#[test]
fn from_abandons_a_source_left_empty_without_a_description() {
    let (fixture, one, fix) = fix_under_at("");
    let written = from(&fixture, &fix, true);
    assert_eq!(written.rewrite.latest, None, "no commit is left for the change");
    let one = fixture.latest(&one);
    assert!(fixture.visible_commits().iter().all(|v| v.commit.change_id != fix.change_id));
    let at = fixture.working_copy_commit();
    assert_eq!(fixture.parents_of(&at), [one.commit]);
    assert_eq!(fixture.held_in(&at, "a.txt"), Held::File(b"1\nTWO\n3\n".to_vec()));
}

#[test]
fn relist_names_the_source_by_its_change_id_and_none_once_abandoned() {
    let (fixture, _, fix) = fix_under_at("");
    let listed = from(&fixture, &fix, false);
    assert_eq!(listed.relist.as_deref(), Some(fix.change_id.as_str()));
    assert_eq!(from(&fixture, &fix, true).relist, None);
}

/// A divergent change ID names several commits, so a later call names the source by its
/// commit ID: the one the listing read, or the one the write left.
#[test]
fn relist_names_a_divergent_source_by_the_commit_id_it_has_after_the_call() {
    let (fixture, one, fix) = fix_under_at("fix");
    let copy = fixture.divergent_copy(&fix, &[&one], "fix copy");
    let with = |rev: &str, apply| {
        open(&fixture)
            .absorb(&AbsorbRequest { from: Some(rev), apply, ..AbsorbRequest::default() })
            .expect("the source absorbs")
    };
    assert_eq!(with(&fix.commit, false).relist.as_deref(), Some(fix.commit.as_str()));
    let written = with(&fix.commit, true);
    let visible = fixture.visible_commits();
    let rewritten = &visible.iter().find(|v| v.description == "fix").expect("the new fix").commit;
    assert_ne!(rewritten.commit, fix.commit);
    assert_ne!(rewritten.commit, copy.commit);
    assert_eq!(written.relist.as_deref(), Some(rewritten.commit.as_str()));
    assert_eq!(with(&rewritten.commit, false).at.as_str(), rewritten.commit);
}

/// A later operation rewrote the commit the ID names. A write into it would make the change
/// one version more, so absorb refuses it and writes nothing.
#[test]
fn a_hidden_source_is_refused_and_nothing_is_written() {
    let (fixture, one, fix) = fix_under_at("fix");
    fixture.divergent_copy(&fix, &[&one], "fix copy");
    fixture.amend_entries(&fix, &[("a.txt", Entry::File(b"1\nTWO\n3\n4\n"))]);
    fixture.check_out_to_disk();
    let with = |apply| {
        open(&fixture).absorb(&AbsorbRequest {
            from: Some(&fix.commit),
            apply,
            ..AbsorbRequest::default()
        })
    };
    let hidden =
        format!("{} names a hidden commit: a later operation rewrote or abandoned it", fix.commit);
    // The listing snapshots @, as every call does, then refuses.
    assert_eq!(refusal(with(false)), hidden);
    let before = fixture.visible_commits();
    assert_eq!(refusal(with(true)), hidden);
    assert_eq!(fixture.visible_commits(), before);
}

#[test]
fn a_binary_file_is_skipped() {
    let fixture = Fixture::new();
    let one = fixture.commit_on(&[], "one", &[("a.txt", b"1\n"), ("d.bin", b"\0one\n")]);
    fixture.check_out(&[&one]);
    fixture.check_out_to_disk();
    std::fs::write(fixture.root().join("d.bin"), b"\0two\n").expect("d.bin is written");
    std::fs::write(fixture.root().join("e.bin"), b"\0new\n").expect("e.bin is written");
    let listing = listed(&fixture, &[], false);
    assert_eq!(listing.hunks, []);
    let binary = "binary file".to_owned();
    assert_eq!(listing.skipped, [("d.bin".into(), binary.clone()), ("e.bin".into(), binary)]);
}

/// An added file goes whole, with no line diff, so its lines have no limit.
#[test]
fn a_changed_file_past_the_line_limit_is_skipped_and_an_added_one_is_not() {
    let long = vec![b'\n'; merge_content::ByteLimit::DEFAULT.max_lines() + 1];
    let fixture = Fixture::new();
    let one = fixture.commit_on(&[], "one", &[("cut.txt", &long), ("grown.txt", b"1\n")]);
    fixture.check_out(&[&one]);
    let wc = fixture.commit_over(
        &[&one],
        "work",
        &[
            ("cut.txt", Some(Entry::File(b"1\n"))),
            ("grown.txt", Some(Entry::File(&long))),
            ("new.txt", Some(Entry::File(&long))),
        ],
    );
    fixture.edit(&wc);
    fixture.check_out_to_disk();
    let listing = listed(&fixture, &[], false);
    let paths: Vec<_> = listing.hunks.iter().map(|hunk| hunk.path.as_str()).collect();
    assert_eq!(paths, ["new.txt"]);
    let long = "too many lines".to_owned();
    assert_eq!(listing.skipped, [("cut.txt".into(), long.clone()), ("grown.txt".into(), long)]);
}

/// A type change skips the path when either side is a binary file, as split does.
#[test]
fn a_binary_file_that_a_symlink_replaces_or_replaces_is_skipped() {
    let fixture = Fixture::new();
    let one = fixture.commit_entries_on(
        &[],
        "one",
        &[
            ("a.bin", Entry::File(b"\0one\n")),
            ("a.txt", Entry::File(b"1\n2\n3\n")),
            ("b.bin", Entry::Symlink("elsewhere")),
        ],
    );
    let fix = fixture.commit_over(
        &[&one],
        "fix",
        &[
            ("a.bin", Some(Entry::Symlink("elsewhere"))),
            ("a.txt", Some(Entry::File(b"1\nTWO\n3\n"))),
            ("b.bin", Some(Entry::File(b"\0two\n"))),
        ],
    );
    let listing = from(&fixture, &fix, false);
    assert_eq!(summary(&listing), [(1, "a.txt", [1, 2, 1, 2], into(&one))]);
    assert_eq!(listing.hunks.len(), 1, "no whole path is listed");
    let binary = "binary file".to_owned();
    assert_eq!(listing.skipped, [("a.bin".into(), binary.clone()), ("b.bin".into(), binary)]);
}

/// An empty file has no lines to annotate: its deletion is a whole path that stays until a
/// choice sends it.
#[test]
fn the_deletion_of_an_empty_file_is_a_whole_path_that_a_new_commit_takes() {
    let fixture = Fixture::new();
    let one = fixture.commit_on(&[], "one", &[("e.txt", b"")]);
    fixture.check_out(&[&one]);
    fixture.check_out_to_disk();
    std::fs::remove_file(fixture.root().join("e.txt")).expect("e.txt is removed");
    let listing = listed(&fixture, &[], false);
    assert_eq!(kinds(&listing), [(1, "e.txt", ChangeKind::Deleted, WHOLE_PATH.to_owned())]);
    let choices = [HunkChoice::New { hunk: 1, commit: 1 }];
    let commits = ["Remove e".to_owned()];
    open(&fixture).absorb(&written(&choices, &commits, &listing.listing)).expect("written");
    let removed = fixture
        .visible_commits()
        .into_iter()
        .find(|v| v.description == "Remove e")
        .expect("the new commit");
    assert!(!fixture.tree_entries(&removed.commit).contains_key("e.txt"));
}
