//! `converge` on jj: the copies of a divergent change listed, and replaced with one commit
//! (spec §7.5.7).

use std::collections::HashMap;

use vcs::VcsError;
use vcs_jj::config::ConfigEnv;
use vcs_jj::testing::{Committed, Fixture, Held};
use vcs_jj::{
    ChangeChoices, ConvergeAllRequest, ConvergeMode, ConvergeOutcome, ConvergeProposal,
    ConvergeRequest, ConvergeValue, Converged, ConvergedAll, DescriptionChoice, Divergences,
    DivergentChange, InheritedConflict, InterdiffSide, JjError, JjRepository, MergedFile, Outside,
    OutsideReason, ProposalRequest,
};

const G: &[u8] = b"a\nb\nc\nd\ne\n";
/// `G` with its first line changed.
const G_FIRST: &[u8] = b"A\nb\nc\nd\ne\n";
/// `G` with its last line changed.
const G_LAST: &[u8] = b"a\nb\nc\nd\nE\n";
/// `G` with both changes.
const G_BOTH: &[u8] = b"A\nb\nc\nd\nE\n";

/// The repository with jj's defaults and no user config.
fn open(fixture: &Fixture) -> JjRepository {
    fixture.open().with_config(ConfigEnv::default())
}

fn list(fixture: &Fixture, revsets: &[&str]) -> Divergences {
    let revsets: Vec<String> = revsets.iter().map(|&revset| revset.to_owned()).collect();
    open(fixture).divergences(&revsets).expect("the changes list")
}

/// The one divergent change `revsets` name.
fn only(fixture: &Fixture, revsets: &[&str]) -> DivergentChange {
    let mut listed = list(fixture, revsets);
    assert_eq!(listed.changes.len(), 1, "{listed:?}");
    listed.changes.remove(0)
}

fn copy_ids(change: &DivergentChange) -> Vec<&str> {
    let mut ids: Vec<&str> = change.copies.iter().map(|copy| copy.id.as_str()).collect();
    ids.sort_unstable();
    ids
}

fn sorted<'a>(commits: &[&'a Committed]) -> Vec<&'a str> {
    let mut ids: Vec<&str> = commits.iter().map(|commit| commit.commit.as_str()).collect();
    ids.sort_unstable();
    ids
}

fn outside(found: &[Outside]) -> Vec<(&str, &str, OutsideReason)> {
    found
        .iter()
        .map(|one| (one.change_id.as_str(), one.commit.full.commit.as_str(), one.reason))
        .collect()
}

/// A repository whose change `one` on `base` has the copies `two`, with the first line of `g`
/// changed, and `three`, with the last.
struct Two {
    fixture: Fixture,
    base: Committed,
    first: Committed,
    last: Committed,
}

fn two(fixture: Fixture, [first, last]: [&str; 2]) -> Two {
    let base = fixture.commit_on(&[], "base", &[("g", G)]);
    let one = fixture.commit_on(&[&base], "one", &[("g", G)]);
    let mut copies = fixture
        .diverge(&one, &[(&[&base], first, &[("g", G_FIRST)]), (&[&base], last, &[("g", G_LAST)])]);
    let last = copies.remove(1);
    let first = copies.remove(0);
    Two { fixture, base, first, last }
}

fn run(fixture: &Fixture, request: &ConvergeRequest<'_>) -> Result<ConvergeOutcome, VcsError> {
    open(fixture).converge(request)
}

const DRY_RUN: ConvergeRequest<'static> = ConvergeRequest { mode: ConvergeMode::DryRun, ..WRITE };
const WRITE: ConvergeRequest<'static> = ConvergeRequest {
    revsets: &[],
    change: None,
    parents_of: None,
    description: None,
    author_of: None,
    files: &[],
    mode: ConvergeMode::Write,
};

fn converged(outcome: Result<ConvergeOutcome, VcsError>) -> Converged {
    match outcome {
        Ok(ConvergeOutcome::Converged(converged)) => *converged,
        other => panic!("expected a solution, got {other:?}"),
    }
}

/// The visible commits of `commit`'s change.
fn visible(fixture: &Fixture, commit: &Committed) -> Vec<String> {
    let mut ids: Vec<String> = fixture
        .visible_commits()
        .into_iter()
        .filter(|one| one.commit.change_id == commit.change_id)
        .map(|one| one.commit.commit)
        .collect();
    ids.sort_unstable();
    ids
}

fn file(bytes: &[u8]) -> Held {
    Held::File(bytes.to_vec())
}

fn on_disk(fixture: &Fixture, path: &str) -> Vec<u8> {
    std::fs::read(fixture.root().join(path)).expect("the file reads")
}

/// The message of a refusal by the backend.
fn refusal(outcome: Result<ConvergeOutcome, VcsError>) -> String {
    match outcome {
        Err(VcsError::Backend { source, .. }) => source.to_string(),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn propose(fixture: &Fixture, request: &ProposalRequest<'_>) -> Result<ConvergeProposal, VcsError> {
    open(fixture).converge_proposal(request)
}

/// The message of a refused proposal.
fn refused_proposal(fixture: &Fixture, request: &ProposalRequest<'_>) -> String {
    match propose(fixture, request) {
        Err(VcsError::Backend { source, .. }) => source.to_string(),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// Copies on `p` and `q` with the descriptions `two` and `three`: both values need a choice.
struct Open {
    fixture: Fixture,
    base: Committed,
    p: Committed,
    q: Committed,
    two: Committed,
    three: Committed,
}

fn open_values() -> Open {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("g", G)]);
    let p = fixture.commit_on(&[&base], "p", &[("g", G)]);
    let q = fixture.commit_on(&[&base], "q", &[("g", G)]);
    let one = fixture.commit_on(&[&base], "one", &[("g", G)]);
    let mut copies =
        fixture.diverge(&one, &[(&[&p], "two", &[("g", G)]), (&[&q], "three", &[("g", G)])]);
    let three = copies.remove(1);
    let two = copies.remove(0);
    Open { fixture, base, p, q, two, three }
}

/// Two copies that give line 3 of `g` the values `X` and `Y`.
fn clash() -> (Fixture, Committed) {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[("g", G)]);
    let one = fixture.commit_on(&[&base], "one", &[("g", G)]);
    let _copies = fixture.diverge(
        &one,
        &[
            (&[&base], "one", &[("g", b"a\nb\nX\nd\ne\n")]),
            (&[&base], "one", &[("g", b"a\nb\nY\nd\ne\n")]),
        ],
    );
    (fixture, one)
}

mod jj_repo {
    use super::*;

    #[test]
    fn copies_are_grouped_by_change() {
        let Two { fixture, base, first, last } = two(Fixture::new(), ["one", "one"]);
        let other = fixture.commit_on(&[&base], "other", &[("g", G)]);
        let three = fixture.diverge(
            &other,
            &[
                (&[&base], "x", &[("g", G)]),
                (&[&base], "y", &[("g", G)]),
                (&[&base], "z", &[("g", G)]),
            ],
        );
        fixture.commit_on(&[&base], "alone", &[("g", G)]);
        let listed = list(&fixture, &[]);
        assert_eq!(listed.skipped, []);
        let found: HashMap<&str, Vec<&str>> = listed
            .changes
            .iter()
            .map(|change| (change.change_id.as_str(), copy_ids(change)))
            .collect();
        let expected = HashMap::from([
            (first.change_id.as_str(), sorted(&[&first, &last])),
            (other.change_id.as_str(), sorted(&three.iter().collect::<Vec<_>>())),
        ]);
        assert_eq!(found, expected);
    }

    #[test]
    fn a_copy_tells_what_the_commit_holds() {
        let Two { fixture, base, first, last } = two(Fixture::new(), ["two\n\nbody\n", "one"]);
        fixture.set_bookmark("n", &first);
        fixture.set_bookmark("m", &first);
        fixture.edit(&first);
        fixture.check_out_to_disk();
        let change = only(&fixture, &[]);
        let copy = |id: &Committed| {
            change.copies.iter().find(|copy| copy.id.as_str() == id.commit).expect("the copy")
        };
        let found = copy(&first);
        assert_eq!(found.description, "two\n\nbody\n");
        assert_eq!(found.bookmarks, ["m", "n"]);
        assert!(found.working_copy);
        assert_eq!(found.conflicts, Vec::<camino::Utf8PathBuf>::new());
        let parents: Vec<&str> = found.parents.iter().map(|p| p.full.commit.as_str()).collect();
        assert_eq!(parents, [base.commit.as_str()]);
        assert!(!copy(&last).working_copy);
        assert_eq!(copy(&last).bookmarks, Vec::<String>::new());
    }

    #[test]
    fn a_value_that_one_copy_changed_is_found() {
        let Two { fixture, base, .. } = two(Fixture::new(), ["one", "two"]);
        let change = only(&fixture, &[]);
        assert_eq!(change.found.description.as_deref(), Some("two"));
        assert_eq!(change.found.parents, Some(vec![vcs::CommitId::new(base.commit)]));
        assert_eq!(change.needs(), []);
    }

    #[test]
    fn values_that_the_copies_changed_differently_need_a_choice() {
        let Open { fixture, .. } = open_values();
        let change = only(&fixture, &[]);
        assert_eq!(change.needs(), [ConvergeValue::Parents, ConvergeValue::Description]);
    }

    #[test]
    fn a_converge_of_one_change_of_several_leaves_the_others() {
        let Two { fixture, base, first, last } = two(Fixture::new(), ["one", "one"]);
        let other = fixture.commit_on(&[&base], "other", &[("g", G)]);
        let copies = fixture.diverge(
            &other,
            &[(&[&base], "other", &[("g", G_FIRST)]), (&[&base], "other", &[("g", G_LAST)])],
        );
        let request = ConvergeRequest { change: Some(&first.change_id), ..WRITE };
        let done = converged(run(&fixture, &request));
        assert_eq!(copy_ids(&done.change), sorted(&[&first, &last]));
        assert_eq!(visible(&fixture, &first), [done.solution.id.to_string()]);
        assert_eq!(visible(&fixture, &other), sorted(&copies.iter().collect::<Vec<_>>()));
        // The change no longer diverges, and the other one is not taken in its place.
        assert!(matches!(run(&fixture, &request), Ok(ConvergeOutcome::NoDivergence(_))));
    }

    #[test]
    fn fetched_copies_with_different_descriptions_need_a_choice() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G)]);
        let one = fixture.commit_on(&[&base], "one", &[("g", G)]);
        fixture.divergent_copy(&one, &[&base], "two");
        assert_eq!(only(&fixture, &[]).needs(), [ConvergeValue::Description]);
    }

    #[test]
    fn a_descendant_of_another_copy_cannot_give_the_parents() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G)]);
        let one = fixture.commit_on(&[&base], "one", &[("g", G)]);
        let between = fixture.commit_on(&[&one], "between", &[("g", G)]);
        let below = fixture.divergent_copy(&one, &[&between], "one");
        let allowed: HashMap<String, bool> = only(&fixture, &[])
            .copies
            .iter()
            .map(|copy| (copy.id.as_str().to_owned(), copy.parents_allowed))
            .collect();
        assert_eq!(allowed, HashMap::from([(one.commit, true), (below.commit, false)]));
    }

    #[test]
    fn an_immutable_copy_hides_the_divergence_and_is_named() {
        let Two { fixture, first, .. } = two(Fixture::new(), ["one", "two"]);
        fixture.set_tag("t", &first);
        let listed = list(&fixture, &[]);
        assert_eq!(listed.changes, []);
        assert_eq!(
            outside(&listed.skipped),
            [(first.change_id.as_str(), first.commit.as_str(), OutsideReason::Immutable)]
        );
    }

    /// `CHANGE/N` in jj names the commit with the number `N`, also when the revset leaves one out.
    #[test]
    fn the_copies_have_the_numbers_that_jj_gives_them() {
        let Two { fixture, base, first, last } = two(Fixture::new(), ["two", "three"]);
        let newest = fixture.divergent_copy(&first, &[&base], "four");
        let change = only(&fixture, &[&format!("{} | {}", first.commit, newest.commit)]);
        let copies: Vec<(usize, &str)> =
            change.copies.iter().map(|copy| (copy.offset, copy.id.as_str())).collect();
        let left: Vec<(usize, &str)> = change
            .outside
            .iter()
            .map(|one| (one.offset, one.commit.full.commit.as_str()))
            .collect();
        assert_eq!(copies.len(), 2);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].1, last.commit);
        assert!(copies[0].0 < copies[1].0, "{copies:?}");
        let mut numbers: Vec<usize> =
            copies.iter().chain(&left).map(|&(number, _)| number).collect();
        numbers.sort_unstable();
        assert_eq!(numbers, [0, 1, 2]);
        let repo = open(&fixture);
        for (number, commit) in copies.into_iter().chain(left) {
            let named = vcs::Repository::commits(&repo, &format!("{}/{number}", change.change_id))
                .expect("jj resolves it");
            assert_eq!(named.iter().map(vcs::CommitId::as_str).collect::<Vec<_>>(), [commit]);
        }
    }

    #[test]
    fn a_copy_outside_the_revset_is_named() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G)]);
        let one = fixture.commit_on(&[&base], "one", &[("g", G)]);
        let copies = fixture.diverge(
            &one,
            &[
                (&[&base], "x", &[("g", G)]),
                (&[&base], "y", &[("g", G)]),
                (&[&base], "z", &[("g", G)]),
            ],
        );
        let revset = format!("{} | {}", copies[0].commit, copies[1].commit);
        let change = only(&fixture, &[&revset]);
        assert_eq!(copy_ids(&change), sorted(&[&copies[0], &copies[1]]));
        assert_eq!(
            outside(&change.outside),
            [(one.change_id.as_str(), copies[2].commit.as_str(), OutsideReason::Revset)]
        );
    }

    #[test]
    fn several_revsets_join() {
        let Two { fixture, first, last, .. } = two(Fixture::new(), ["one", "two"]);
        let change = only(&fixture, &[&first.commit, &last.commit]);
        assert_eq!(copy_ids(&change), sorted(&[&first, &last]));
    }

    #[test]
    fn the_converge_revset_of_the_user_is_the_default() {
        let Two { fixture, .. } = two(Fixture::new(), ["one", "two"]);
        let config = tempfile::tempdir().expect("a temporary directory");
        let path = config.path().join("config.toml");
        std::fs::write(&path, "revsets.converge = \"none()\"\n").expect("the config is written");
        let path = path.to_str().expect("UTF-8").to_owned();
        let environment = HashMap::from([("JJ_CONFIG".to_owned(), path)]);
        let listed = fixture
            .open()
            .with_config(ConfigEnv { environment, ..ConfigEnv::default() })
            .divergences(&[])
            .expect("the changes list");
        assert_eq!((listed.changes, listed.skipped), (Vec::new(), Vec::new()));
        assert_eq!(list(&fixture, &[]).changes.len(), 1, "jj's default lists the change");
    }

    #[test]
    fn a_revset_that_names_an_unknown_commit_is_refused() {
        let Two { fixture, .. } = two(Fixture::new(), ["one", "two"]);
        match open(&fixture).divergences(&["nothing".to_owned()]) {
            Err(VcsError::UnknownRevision(rev)) => assert_eq!(rev, "nothing"),
            other => panic!("expected an unknown revision, got {other:?}"),
        }
    }

    #[test]
    fn the_copies_become_one_commit_with_both_edits() {
        for fixture in [Fixture::colocated(), Fixture::internal()] {
            let Two { fixture, base, first, .. } = two(fixture, ["one", "two"]);
            let operations = fixture.operation_count();
            let found = converged(run(&fixture, &WRITE));
            assert!(found.rewrite.written && found.rewrite.resolved && !found.rewrite.stale);
            assert_eq!(found.solution.conflicts, Vec::<camino::Utf8PathBuf>::new());
            assert_eq!(visible(&fixture, &first), [found.solution.id.as_str()]);
            let solution = fixture.latest(&first);
            assert_eq!(fixture.held_in(&solution, "g"), file(G_BOTH));
            assert_eq!(fixture.parents_of(&solution), [base.commit]);
            assert_eq!(found.solution.description, "two");
            assert_eq!(found.rewrite.latest, Some(found.solution.id));
            assert_eq!(fixture.operation_count(), operations + 1);
            let change = found.solution.change.id(vcs::IdKind::Change).to_owned();
            assert_eq!(
                fixture.operations().first().map(|op| op.description.clone()),
                Some(format!("converge {change} in triad"))
            );
        }
    }

    #[test]
    fn edits_of_the_same_line_leave_a_conflict() {
        let (fixture, one) = clash();
        let found = converged(run(&fixture, &WRITE));
        assert_eq!(found.solution.conflicts, ["g"]);
        assert!(!found.rewrite.resolved);
        assert_eq!(fixture.held_in(&fixture.latest(&one), "g"), Held::Conflict);
    }

    #[test]
    fn three_copies_become_one() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G)]);
        let one = fixture.commit_on(&[&base], "one", &[("g", G)]);
        let _copies = fixture.diverge(
            &one,
            &[
                (&[&base], "one", &[("g", G_FIRST)]),
                (&[&base], "one", &[("g", G_LAST)]),
                (&[&base], "one", &[("g", G), ("h", b"h\n")]),
            ],
        );
        converged(run(&fixture, &WRITE));
        let solution = fixture.latest(&one);
        assert_eq!(fixture.held_in(&solution, "g"), file(G_BOTH));
        assert_eq!(fixture.held_in(&solution, "h"), file(b"h\n"));
    }

    #[test]
    fn descendants_of_each_copy_rebase() {
        let Two { fixture, first, last, .. } = two(Fixture::new(), ["one", "one"]);
        let above_first = fixture.commit_merged(&[&first], "above first", &[]);
        let above_last = fixture.commit_merged(&[&last], "above last", &[]);
        let found = converged(run(&fixture, &WRITE));
        for child in [&above_first, &above_last] {
            assert_eq!(
                fixture.parents_of(&fixture.latest(child)),
                [found.solution.id.as_str()],
                "the child is on the solution"
            );
        }
        let mut listed: Vec<&str> =
            found.rewrite.rewritten.iter().map(|one| one.change.full.commit.as_str()).collect();
        listed.sort_unstable();
        assert_eq!(listed, sorted(&[&above_first, &above_last]));
    }

    #[test]
    fn bookmarks_and_the_working_copy_move_to_the_solution() {
        let Two { fixture, first, last, .. } = two(Fixture::new(), ["one", "one"]);
        fixture.set_bookmark("m", &first);
        fixture.edit(&last);
        fixture.check_out_to_disk();
        let found = converged(run(&fixture, &WRITE));
        assert_eq!(fixture.bookmark("m").as_deref(), Some(found.solution.id.as_str()));
        assert_eq!(fixture.working_copy_id(), found.solution.id.as_str());
        assert_eq!(on_disk(&fixture, "g"), G_BOTH);
        assert!(!found.rewrite.stale);
    }

    #[test]
    fn an_edit_on_disk_goes_into_the_solution() {
        let Two { fixture, first, last, .. } = two(Fixture::new(), ["one", "one"]);
        fixture.edit(&last);
        fixture.check_out_to_disk();
        fixture.write("h", b"h\n");
        converged(run(&fixture, &WRITE));
        let solution = fixture.latest(&first);
        assert_eq!(fixture.held_in(&solution, "h"), file(b"h\n"));
        assert_eq!(fixture.held_in(&solution, "g"), file(G_BOTH));
    }

    #[test]
    fn fetched_copies_with_one_description_merge_over_the_parents() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G)]);
        let one = fixture.commit_on(&[&base], "one", &[("g", G_FIRST)]);
        fixture.divergent_copy(&one, &[&base], "one");
        converged(run(&fixture, &WRITE));
        assert_eq!(fixture.held_in(&fixture.latest(&one), "g"), file(G_FIRST));
    }

    #[test]
    fn a_copy_outside_the_revset_stays() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G)]);
        let one = fixture.commit_on(&[&base], "one", &[("g", G)]);
        let copies = fixture.diverge(
            &one,
            &[
                (&[&base], "one", &[("g", G_FIRST)]),
                (&[&base], "one", &[("g", G_LAST)]),
                (&[&base], "third", &[("g", G)]),
            ],
        );
        let revsets = [copies[0].commit.clone(), copies[1].commit.clone()];
        let found = converged(run(&fixture, &ConvergeRequest { revsets: &revsets, ..WRITE }));
        let mut expected = vec![found.solution.id.into_string(), copies[2].commit.clone()];
        expected.sort_unstable();
        assert_eq!(visible(&fixture, &one), expected);
    }

    #[test]
    fn an_immutable_copy_is_refused() {
        let Two { fixture, first, last, .. } = two(Fixture::new(), ["one", "one"]);
        fixture.set_tag("t", &first);
        let operations = fixture.operation_count();
        let revsets = ["divergent()".to_owned()];
        let refused = run(&fixture, &ConvergeRequest { revsets: &revsets, ..WRITE });
        assert!(
            matches!(&refused, Err(VcsError::Immutable(id)) if first.commit.starts_with(id)),
            "{refused:?}"
        );
        assert_eq!(fixture.operation_count(), operations);
        assert_eq!(visible(&fixture, &first), sorted(&[&first, &last]));
    }

    #[test]
    fn several_divergent_changes_are_refused() {
        let Two { fixture, base, first, .. } = two(Fixture::new(), ["one", "one"]);
        let other = fixture.commit_on(&[&base], "other", &[("g", G)]);
        fixture.divergent_copy(&other, &[&base], "other copy");
        let operations = fixture.operation_count();
        let message = refusal(run(&fixture, &WRITE));
        let named = message
            .strip_prefix("2 changes are divergent; name one with -r 'change_id(CHANGE)': ")
            .unwrap_or_else(|| panic!("{message}"));
        let mut named: Vec<&str> = named.split(", ").collect();
        named.sort_unstable();
        let mut expected = [first.change_id.as_str(), other.change_id.as_str()];
        expected.sort_unstable();
        assert_eq!(named, expected);
        assert_eq!(fixture.operation_count(), operations);
    }

    #[test]
    fn no_divergence_writes_nothing() {
        let fixture = Fixture::new();
        fixture.commit_on(&[], "base", &[("g", G)]);
        let operations = fixture.operation_count();
        match run(&fixture, &WRITE) {
            Ok(ConvergeOutcome::NoDivergence(found)) => assert_eq!(found.changes, []),
            other => panic!("expected no divergence, got {other:?}"),
        }
        assert_eq!(fixture.operation_count(), operations);
    }

    #[test]
    fn a_value_without_a_choice_writes_nothing() {
        let Open { fixture, two, .. } = open_values();
        let operations = fixture.operation_count();
        let needs = |request: &ConvergeRequest<'_>| match run(&fixture, request) {
            Ok(ConvergeOutcome::NeedsChoice { needs, .. }) => needs,
            other => panic!("expected a choice, got {other:?}"),
        };
        assert_eq!(needs(&WRITE), [ConvergeValue::Parents, ConvergeValue::Description]);
        let parents = ConvergeRequest { parents_of: Some(&two.commit), ..WRITE };
        assert_eq!(needs(&parents), [ConvergeValue::Description]);
        assert_eq!(fixture.operation_count(), operations);
    }

    #[test]
    fn the_choices_make_the_solution() {
        let Open { fixture, q, two, three, .. } = open_values();
        let found = converged(run(
            &fixture,
            &ConvergeRequest {
                parents_of: Some(&three.commit),
                description: Some(DescriptionChoice::Of(&two.commit)),
                ..WRITE
            },
        ));
        assert_eq!(fixture.parents_of(&fixture.latest(&two)), [q.commit]);
        assert_eq!(found.solution.description, "two");
    }

    #[test]
    fn a_text_becomes_the_description() {
        let Two { fixture, .. } = two(Fixture::new(), ["two", "three"]);
        let description = Some(DescriptionChoice::Text("new\n"));
        let found = converged(run(&fixture, &ConvergeRequest { description, ..WRITE }));
        assert_eq!(found.solution.description, "new\n");
    }

    #[test]
    fn a_choice_replaces_a_value_that_jj_found() {
        let Two { fixture, first, .. } = two(Fixture::new(), ["one", "two"]);
        let description = Some(DescriptionChoice::Of(&first.commit));
        let found = converged(run(&fixture, &ConvergeRequest { description, ..WRITE }));
        assert_eq!(found.solution.description, "one");
    }

    #[test]
    fn the_author_of_a_copy_is_taken() {
        let Two { fixture, first, last, .. } = two(Fixture::new(), ["one", "one"]);
        let _other = fixture.reauthor(&last, "other", "other@example.com");
        let author = |author_of| {
            let mode = ConvergeMode::DryRun;
            converged(run(&fixture, &ConvergeRequest { author_of, mode, ..WRITE })).solution.author
        };
        assert_eq!(author(None).name, "other", "jj finds the author that one copy changed");
        let chosen = author(Some(first.commit.as_str()));
        assert_eq!((chosen.name.as_str(), chosen.email.as_str()), ("triad", "triad@example.com"));
        assert_eq!(chosen.time, vcs::Timestamp { seconds: 981_173_106, offset_seconds: 0 });
    }

    #[test]
    fn a_copy_that_descends_from_another_converges_onto_the_parents_of_the_other() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G)]);
        let one = fixture.commit_on(&[&base], "one", &[("g", G_FIRST)]);
        let below = fixture.divergent_copy(&one, &[&one], "one");
        let below = fixture.amend(&below, &[("g", G_BOTH)]);
        let operations = fixture.operation_count();
        let refused = run(&fixture, &ConvergeRequest { parents_of: Some(&below.commit), ..WRITE });
        assert_eq!(
            refusal(refused),
            format!(
                "{} is a descendant of another copy; its parents cannot be the parents of the solution",
                below.commit
            )
        );
        assert_eq!(fixture.operation_count(), operations);
        let found = converged(run(&fixture, &WRITE));
        assert_eq!(visible(&fixture, &one), [found.solution.id.as_str()]);
        let solution = fixture.latest(&one);
        assert_eq!(fixture.parents_of(&solution), [base.commit]);
        assert_eq!(fixture.held_in(&solution, "g"), file(G_BOTH));
    }

    #[test]
    fn a_commit_that_is_no_copy_is_refused() {
        let Open { fixture, base, p, two, three, .. } = open_values();
        let operations = fixture.operation_count();
        let both = format!("{} | {}", two.commit, three.commit);
        for copy in [base.commit.as_str(), p.commit.as_str(), &both] {
            let message = format!("{copy} does not name one copy of {}", two.change_id);
            for request in [
                ConvergeRequest { parents_of: Some(copy), ..WRITE },
                ConvergeRequest { description: Some(DescriptionChoice::Of(copy)), ..WRITE },
                ConvergeRequest { author_of: Some(copy), ..WRITE },
            ] {
                assert_eq!(refusal(run(&fixture, &request)), message);
            }
        }
        assert_eq!(fixture.operation_count(), operations);
    }

    #[test]
    fn a_dry_run_changes_nothing_and_reports_the_write() {
        let Two { fixture, first, last, .. } = two(Fixture::new(), ["one", "two"]);
        fixture.commit_merged(&[&first], "above", &[]);
        let operations = fixture.operation_count();
        // The IDs of the commits have the time of the write in them, so each run has one time.
        let environment = [("JJ_TIMESTAMP".to_owned(), "2001-02-03T04:05:07+00:00".to_owned())];
        let config = ConfigEnv { environment: environment.into(), ..ConfigEnv::default() };
        let run = |request| converged(fixture.open().with_config(config.clone()).converge(request));
        let preview = run(&DRY_RUN);
        assert!(!preview.rewrite.written);
        assert_eq!(preview.rewrite.latest, None);
        assert_eq!(fixture.operation_count(), operations);
        assert_eq!(visible(&fixture, &first), sorted(&[&first, &last]));
        let written = run(&WRITE);
        let values = |found: &Converged| {
            let solution = found.solution.clone();
            (solution.description, solution.parents, solution.author, solution.conflicts)
        };
        assert_eq!(values(&preview), values(&written));
        assert_eq!(preview.rewrite.rewritten.len(), 1);
        assert_eq!(preview.rewrite.rewritten, written.rewrite.rewritten);
    }

    #[test]
    fn a_copy_compares_with_the_solution_of_a_dry_run() {
        let Two { fixture, first, .. } = two(Fixture::new(), ["one", "one"]);
        let preview = converged(run(&fixture, &DRY_RUN));
        let repo = open(&fixture);
        let interdiff = repo
            .interdiff_of(&vcs::CommitId::new(first.commit), &preview.solution.id)
            .expect("the comparison");
        assert_eq!(repo.interdiff_paths(&interdiff).expect("the paths"), ["g"]);
        assert_eq!(
            repo.interdiff_sides(&interdiff, "g".into()).expect("the sides"),
            [InterdiffSide::File(G_FIRST.to_vec()), InterdiffSide::File(G_BOTH.to_vec())]
        );
    }

    #[test]
    fn a_solution_compares_with_its_parents() {
        let Two { fixture, .. } = two(Fixture::new(), ["one", "one"]);
        let preview = converged(run(&fixture, &DRY_RUN));
        let repo = open(&fixture);
        let changes = repo.changes_of(&preview.solution.id).expect("the comparison");
        assert_eq!(repo.interdiff_paths(&changes).expect("the paths"), ["g"]);
        assert_eq!(
            repo.interdiff_sides(&changes, "g".into()).expect("the sides"),
            [InterdiffSide::File(G.to_vec()), InterdiffSide::File(G_BOTH.to_vec())]
        );
    }

    /// The parents of the solution of the upper change are a merge, and one of them is the
    /// solution of the lower change, which the dry run leaves out of the repository.
    #[test]
    fn a_solution_over_a_merge_with_another_solution_compares_with_the_merge() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G)]);
        let side = fixture.commit_on(&[&base], "side", &[("g", G), ("s", b"s\n")]);
        let lower = fixture.commit_on(&[&base], "lower", &[("g", G)]);
        let upper = fixture.commit_on(&[&base], "upper", &[("g", G)]);
        let lowers = fixture.diverge(
            &lower,
            &[
                (&[&base], "lower", &[("g", G_FIRST)]),
                (&[&base], "lower", &[("g", G_FIRST), ("l", b"l\n")]),
            ],
        );
        let uppers = fixture.diverge(
            &upper,
            &[
                (&[&lowers[0], &side], "upper", &[("g", G_FIRST), ("s", b"s\n"), ("u", b"u\n")]),
                (
                    &[&lowers[1], &side],
                    "upper",
                    &[("g", G_FIRST), ("l", b"l\n"), ("s", b"s\n"), ("u", b"u\n")],
                ),
            ],
        );
        let over = ChangeChoices { parents_of: Some(&uppers[0].commit), ..plain(&upper) };
        let preview = all_converged(&fixture, &[plain(&lower), over], ConvergeMode::DryRun);
        let solution = &preview
            .changes
            .iter()
            .find(|one| one.change.change_id == upper.change_id)
            .expect("the upper change")
            .solution;
        let repo = open(&fixture);
        let changes = repo.changes_of(&solution.id).expect("the comparison");
        assert_eq!(repo.interdiff_paths(&changes).expect("the paths"), ["u"]);
    }

    #[test]
    fn the_conflict_of_a_dry_run_opens() {
        let (fixture, _) = clash();
        let preview = converged(run(&fixture, &DRY_RUN));
        let conflict = open(&fixture)
            .conflict_at(&preview.solution.id, "g".into())
            .expect("the commit reads")
            .expect("a conflict");
        let mut sides: Vec<&[u8]> = conflict
            .sides
            .iter()
            .map(|side| match &side.content {
                vcs::TermContent::File { bytes, .. } => bytes.as_ref(),
                other => panic!("a file, got {other:?}"),
            })
            .collect();
        sides.sort_unstable();
        assert_eq!(sides, [b"a\nb\nX\nd\ne\n", b"a\nb\nY\nd\ne\n"]);
    }

    #[test]
    fn a_write_at_the_preview_goes_in() {
        let Two { fixture, first, .. } = two(Fixture::new(), ["one", "one"]);
        let preview = converged(run(&fixture, &DRY_RUN));
        let mode = ConvergeMode::WriteAt(&preview.rewrite.operation);
        let found = converged(run(&fixture, &ConvergeRequest { mode, ..WRITE }));
        assert!(found.rewrite.written);
        assert_eq!(visible(&fixture, &first), [found.solution.id.as_str()]);
    }

    #[test]
    fn a_write_after_another_operation_is_refused() {
        let Two { fixture, base, first, last } = two(Fixture::new(), ["one", "one"]);
        let previewed = converged(run(&fixture, &DRY_RUN)).rewrite.operation;
        fixture.commit_on(&[&base], "between", &[("g", G)]);
        let mode = ConvergeMode::WriteAt(&previewed);
        let refused = run(&fixture, &ConvergeRequest { mode, ..WRITE });
        let Err(VcsError::Backend { source, .. }) = refused else { panic!("{refused:?}") };
        match source.downcast_ref::<JjError>() {
            Some(JjError::ChangedSincePreview(op)) => assert!(previewed.starts_with(op.as_str())),
            other => panic!("expected a changed repository, got {other:?}"),
        }
        assert_eq!(visible(&fixture, &first), sorted(&[&first, &last]));
    }

    #[test]
    fn an_unknown_commit_is_still_an_unknown_revision() {
        let Two { fixture, first, .. } = two(Fixture::new(), ["one", "one"]);
        let unknown = vcs::CommitId::new("1".repeat(40));
        let repo = open(&fixture);
        let found = [
            repo.conflict_at(&unknown, "g".into()).map(|_| ()),
            repo.interdiff_of(&vcs::CommitId::new(first.commit), &unknown).map(|_| ()),
        ];
        for one in found {
            match one {
                Err(VcsError::UnknownRevision(rev)) => assert_eq!(rev, unknown.as_str()),
                other => panic!("expected an unknown revision, got {other:?}"),
            }
        }
    }

    /// The commit that `error` names as hidden.
    fn hidden<T: std::fmt::Debug>(outcome: Result<T, VcsError>) -> String {
        let Err(VcsError::Backend { source, .. }) = outcome else { panic!("{outcome:?}") };
        match source.downcast_ref::<JjError>() {
            Some(JjError::HiddenSource(rev)) => rev.clone(),
            other => panic!("expected a hidden commit, got {other:?}"),
        }
    }

    #[test]
    fn a_copy_that_the_snapshot_rewrites_is_refused_by_its_old_id() {
        let Two { fixture, first, last, .. } = two(Fixture::new(), ["one", "one"]);
        fixture.edit(&last);
        fixture.check_out_to_disk();
        fixture.write("h", b"h\n");
        let revsets = [first.commit.clone(), last.commit.clone()];
        let refused = run(&fixture, &ConvergeRequest { revsets: &revsets, ..WRITE });
        assert_eq!(hidden(refused), last.commit);
        let now = fixture.working_copy_commit();
        assert_eq!(visible(&fixture, &first), sorted(&[&first, &now]));
        assert_eq!(fixture.held_in(&now, "h"), file(b"h\n"));
        let chosen = ConvergeRequest { parents_of: Some(&last.commit), ..WRITE };
        assert_eq!(hidden(run(&fixture, &chosen)), last.commit);
    }

    #[test]
    fn a_commit_and_its_hidden_version_are_no_divergence() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G)]);
        let old = fixture.commit_on(&[&base], "one", &[("g", G)]);
        let new = fixture.amend(&old, &[("g", G_FIRST)]);
        let revsets = [old.commit.clone(), new.commit.clone()];
        assert_eq!(hidden(open(&fixture).divergences(&revsets)), old.commit);
        let refused = run(&fixture, &ConvergeRequest { revsets: &revsets, ..WRITE });
        assert_eq!(hidden(refused), old.commit);
        assert_eq!(visible(&fixture, &new), [new.commit]);
    }

    #[test]
    fn a_proposal_names_the_copy_of_each_choice_and_writes_nothing() {
        let Open { fixture, two, three, .. } = open_values();
        let change = only(&fixture, &[]);
        let operations = fixture.operation_count();
        let request = ProposalRequest {
            revsets: &[],
            listed_at: &change.listing,
            parents_of: Some(&two.commit[..12]),
            description_of: Some(&three.commit),
            author_of: None,
        };
        let proposal = propose(&fixture, &request).expect("a proposal");
        assert_eq!(proposal.listed.changes, std::slice::from_ref(&change));
        assert_eq!(proposal.parents.as_ref().map(vcs::CommitId::as_str), Some(&*two.commit));
        assert_eq!(proposal.description.as_ref().map(vcs::CommitId::as_str), Some(&*three.commit));
        assert_eq!(proposal.author, None);
        assert_eq!(fixture.operation_count(), operations);
    }

    #[test]
    fn a_proposal_takes_the_token_of_its_change_from_a_list_of_several() {
        let Two { fixture, base, first, .. } = two(Fixture::new(), ["two", "three"]);
        let other = fixture.commit_on(&[&base], "other", &[("g", G)]);
        fixture.divergent_copy(&other, &[&base], "again");
        let listed = list(&fixture, &[]);
        assert_eq!(listed.changes.len(), 2);
        let change = listed
            .changes
            .iter()
            .find(|change| change.change_id == first.change_id)
            .expect("the change is listed");
        let all = ProposalRequest {
            revsets: &[],
            listed_at: &change.listing,
            parents_of: None,
            description_of: None,
            author_of: None,
        };
        assert!(refused_proposal(&fixture, &all).starts_with("2 changes are divergent; name one"));
        let revsets = [format!("change_id({})", first.change_id)];
        let one = ProposalRequest { revsets: &revsets, ..all };
        let proposal = propose(&fixture, &one).expect("a proposal");
        assert_eq!(proposal.listed.changes, std::slice::from_ref(change));
        let revsets = [format!("change_id({})", other.change_id)];
        assert_eq!(
            refused_proposal(&fixture, &ProposalRequest { revsets: &revsets, ..all }),
            format!("the changes differ from listing {}; list the changes again", change.listing)
        );
    }

    #[test]
    fn a_proposal_for_an_earlier_or_unknown_listing_is_refused() {
        let Two { fixture, base, .. } = two(Fixture::new(), ["two", "three"]);
        let listed = list(&fixture, &[]);
        let token = listed.changes[0].listing.clone();
        let request = ProposalRequest {
            revsets: &[],
            listed_at: &token,
            parents_of: None,
            description_of: None,
            author_of: None,
        };
        assert_eq!(
            refused_proposal(&fixture, &ProposalRequest { listed_at: "abc", ..request }),
            "abc is not the token of a listing; list the changes again"
        );
        fixture.set_bookmark("moved", &base);
        assert_eq!(
            refused_proposal(&fixture, &request),
            format!(
                "the repository changed since operation {}; list the divergent changes again",
                &listed.operation[..vcs_jj::SHORT_ID]
            )
        );
    }

    #[test]
    fn a_proposal_with_a_choice_that_cannot_be_written_is_refused() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G)]);
        let lower = fixture.commit_on(&[&base], "one", &[("g", G)]);
        let upper = fixture.divergent_copy(&lower, &[&lower], "one");
        let token = only(&fixture, &[]).listing;
        let request = ProposalRequest {
            revsets: &[],
            listed_at: &token,
            parents_of: None,
            description_of: None,
            author_of: None,
        };
        assert_eq!(
            refused_proposal(
                &fixture,
                &ProposalRequest { parents_of: Some(&upper.commit), ..request }
            ),
            format!(
                "{} is a descendant of another copy; its parents cannot be the parents of the \
                 solution",
                upper.commit
            )
        );
        for named in [
            ProposalRequest { parents_of: Some(&base.commit), ..request },
            ProposalRequest { description_of: Some(&base.commit), ..request },
            ProposalRequest { author_of: Some(&base.commit), ..request },
        ] {
            assert_eq!(
                refused_proposal(&fixture, &named),
                format!("{} does not name one copy of {}", base.commit, lower.change_id)
            );
        }
    }

    /// Copies that change the first line of `g` in two ways, and `h` in one copy.
    fn clashing() -> Two {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G), ("h", b"old\n")]);
        let one = fixture.commit_on(&[&base], "one", &[("g", G), ("h", b"old\n")]);
        let mut copies = fixture.diverge(
            &one,
            &[
                (&[&base], "one", &[("g", G_FIRST), ("h", b"new\n")]),
                (&[&base], "one", &[("g", b"z\nb\nc\nd\ne\n"), ("h", b"old\n")]),
            ],
        );
        let last = copies.remove(1);
        let first = copies.remove(0);
        Two { fixture, base, first, last }
    }

    fn merged<'a>(path: &'a str, content: &'a [u8]) -> MergedFile<'a> {
        MergedFile { path: path.into(), content, marker_length: MARKER_LENGTH }
    }

    const MARKER_LENGTH: usize = 7;

    #[test]
    fn the_solution_takes_a_resolved_conflict_and_an_edited_merge() {
        let Two { fixture, first, .. } = clashing();
        assert_eq!(converged(run(&fixture, &DRY_RUN)).solution.conflicts, ["g"]);
        let files = [merged("g", b"A and z\nb\nc\nd\ne\n"), merged("h", b"newer\n")];
        let found = converged(run(&fixture, &ConvergeRequest { files: &files, ..WRITE }));
        assert_eq!(found.solution.conflicts, Vec::<camino::Utf8PathBuf>::new());
        assert_eq!(visible(&fixture, &first), [found.solution.id.as_str()]);
        let written = fixture.visible_commits();
        let written = written.iter().find(|one| one.commit.change_id == first.change_id);
        let text = fixture.tree_text(&written.expect("the solution is visible").commit);
        assert_eq!(text["g"], "A and z\nb\nc\nd\ne\n");
        assert_eq!(text["h"], "newer\n");
    }

    #[test]
    fn an_edited_merge_leaves_the_conflicts_of_other_files() {
        let Two { fixture, .. } = clashing();
        let files = [merged("h", b"newer\n")];
        let found = converged(run(&fixture, &ConvergeRequest { files: &files, ..WRITE }));
        assert_eq!(found.solution.conflicts, ["g"]);
    }

    /// The child changes only `h`, so a resolved `g` leaves it no conflict.
    #[test]
    fn a_resolved_conflict_does_not_reach_a_descendant() {
        let Two { fixture, first, .. } = clashing();
        fixture.commit_on(&[&first], "child", &[("g", G_FIRST), ("h", b"child\n")]);
        let gained = |files: &[MergedFile<'_>]| {
            let found = converged(run(&fixture, &ConvergeRequest { files, ..DRY_RUN }));
            found.rewrite.rewritten.iter().map(|one| one.gained().len()).collect::<Vec<_>>()
        };
        assert_eq!(gained(&[]), [1]);
        assert_eq!(gained(&[merged("g", b"A and z\nb\nc\nd\ne\n")]), [0]);
    }

    #[test]
    fn a_file_that_the_solution_does_not_hold_is_refused_and_nothing_is_written() {
        let Two { fixture, first, last, .. } = clashing();
        let files = [merged("absent", b"text\n")];
        let refused = run(&fixture, &ConvergeRequest { files: &files, ..WRITE });
        assert_eq!(refusal(refused), "absent is not a file in the merged commit");
        assert_eq!(visible(&fixture, &first), sorted(&[&first, &last]));
    }

    #[test]
    fn a_second_save_of_a_file_follows_the_first() {
        let Two { fixture, first, .. } = clashing();
        let files = [merged("g", b"fixed\n"), merged("g", b"fixed again\n")];
        let found = converged(run(&fixture, &ConvergeRequest { files: &files, ..WRITE }));
        assert_eq!(found.solution.conflicts, Vec::<camino::Utf8PathBuf>::new());
        let written = fixture.visible_commits();
        let written = written.iter().find(|one| one.commit.change_id == first.change_id);
        let text = fixture.tree_text(&written.expect("the solution is visible").commit);
        assert_eq!(text["g"], "fixed again\n");
    }

    /// Copies that change `g` in one and delete it in the other.
    fn changed_and_deleted() -> Two {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G), ("h", b"h\n")]);
        let one = fixture.commit_on(&[&base], "one", &[("g", G), ("h", b"h\n")]);
        let mut copies = fixture.diverge(
            &one,
            &[
                (&[&base], "one", &[("g", G_FIRST), ("h", b"h\n")]),
                (&[&base], "one", &[("h", b"h\n")]),
            ],
        );
        let last = copies.remove(1);
        let first = copies.remove(0);
        Two { fixture, base, first, last }
    }

    #[test]
    fn a_conflict_with_a_deletion_that_is_left_without_text_deletes_the_file() {
        for (files, expected) in [
            (&[merged("g", b"")][..], None),
            (&[merged("g", b"\xEF\xBB\xBF")][..], None),
            // A later save of the file reads against the conflict that the deletion resolved.
            (&[merged("g", b""), merged("g", b"kept\n")][..], Some("kept\n")),
        ] {
            let Two { fixture, first, .. } = changed_and_deleted();
            assert_eq!(converged(run(&fixture, &DRY_RUN)).solution.conflicts, ["g"]);
            let found = converged(run(&fixture, &ConvergeRequest { files, ..WRITE }));
            assert_eq!(found.solution.conflicts, Vec::<camino::Utf8PathBuf>::new());
            let written = fixture.visible_commits();
            let written = written.iter().find(|one| one.commit.change_id == first.change_id);
            let text = fixture.tree_text(&written.expect("the solution is visible").commit);
            assert_eq!(text.get("g").map(String::as_str), expected);
            assert_eq!(text["h"], "h\n");
        }
    }

    fn plain(change: &Committed) -> ChangeChoices<'_> {
        ChangeChoices {
            change: &change.change_id,
            parents_of: None,
            description: None,
            author_of: None,
            files: &[],
        }
    }

    fn all(
        fixture: &Fixture,
        changes: &[ChangeChoices<'_>],
        mode: ConvergeMode<'_>,
    ) -> Result<Option<ConvergedAll>, VcsError> {
        open(fixture).converge_all(&ConvergeAllRequest { revsets: &[], changes, mode })
    }

    fn all_converged(
        fixture: &Fixture,
        changes: &[ChangeChoices<'_>],
        mode: ConvergeMode<'_>,
    ) -> ConvergedAll {
        all(fixture, changes, mode).expect("the changes converge").expect("a solution for each")
    }

    /// The one visible commit of the change of `commit`, and its files.
    fn held(
        fixture: &Fixture,
        commit: &Committed,
    ) -> (Committed, std::collections::BTreeMap<String, String>) {
        assert_eq!(visible(fixture, commit).len(), 1, "one commit is visible");
        let latest = fixture.latest(commit);
        let text = fixture.tree_text(&latest);
        (latest, text)
    }

    /// A change `upper` over a change `lower`, both copied: the stack was rewritten in two
    /// places. `lower` changes the first line of `g` in two ways, and `upper` writes `h` in two
    /// ways.
    struct Stack {
        fixture: Fixture,
        lower: Committed,
        upper: Committed,
        upper_copy: Committed,
    }

    fn stack() -> Stack {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G), ("h", b"old\n")]);
        let lower = fixture.commit_on(&[&base], "lower", &[("g", G), ("h", b"old\n")]);
        // On `base`, so that no child keeps the first version of `lower` visible.
        let upper = fixture.commit_on(&[&base], "upper", &[("g", G), ("h", b"old\n")]);
        let z: &[u8] = b"z\nb\nc\nd\ne\n";
        let lowers = fixture.diverge(
            &lower,
            &[
                (&[&base], "lower", &[("g", G_FIRST), ("h", b"old\n")]),
                (&[&base], "lower", &[("g", z), ("h", b"old\n")]),
            ],
        );
        let mut uppers = fixture.diverge(
            &upper,
            &[
                (&[&lowers[0]], "upper", &[("g", G_FIRST), ("h", b"one\n")]),
                (&[&lowers[1]], "upper", &[("g", z), ("h", b"two\n")]),
            ],
        );
        let upper = uppers.remove(0);
        let upper_copy = uppers.remove(0);
        Stack { fixture, lower, upper, upper_copy }
    }

    #[test]
    fn two_changes_converge_in_one_operation() {
        let Two { fixture, base, first, .. } = two(Fixture::new(), ["one", "one"]);
        let other = fixture.commit_on(&[&base], "other", &[("g", G)]);
        fixture.divergent_copy(&other, &[&base], "other copy");
        let chosen =
            ChangeChoices { description: Some(DescriptionChoice::Text("both\n")), ..plain(&other) };
        let operations = fixture.operation_count();
        let found = all_converged(&fixture, &[plain(&first), chosen], ConvergeMode::Write);
        assert_eq!(fixture.operation_count(), operations + 1);
        let (one, text) = held(&fixture, &first);
        assert_eq!(text["g"].as_bytes(), G_BOTH);
        let (both, _) = held(&fixture, &other);
        let ids: Vec<&str> = found.changes.iter().map(|one| one.solution.id.as_str()).collect();
        assert_eq!(ids, [one.commit.as_str(), both.commit.as_str()]);
        assert_eq!(found.changes[1].solution.description, "both\n");
        assert_eq!(found.rewrite.rewritten, []);
    }

    /// The converge rebases the copy that stays out, which gives it another commit ID.
    #[test]
    fn a_copy_outside_the_revset_over_a_converged_copy_stays() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G)]);
        let one = fixture.commit_on(&[&base], "one", &[("g", G)]);
        let copies = fixture.diverge(
            &one,
            &[(&[&base], "one", &[("g", G_FIRST)]), (&[&base], "one", &[("g", G_LAST)])],
        );
        let _ = fixture.divergent_copy(&one, &[&copies[0]], "third");
        let revsets = [copies[0].commit.clone(), copies[1].commit.clone()];
        for mode in [ConvergeMode::DryRun, ConvergeMode::Write] {
            let request = ConvergeAllRequest { revsets: &revsets, changes: &[plain(&one)], mode };
            let found = open(&fixture).converge_all(&request).expect("the change converges");
            let found = found.expect("a solution").changes.remove(0).solution;
            assert_eq!(found.description, "one");
            assert_eq!(found.parents[0].full.commit, base.commit);
            if mode == ConvergeMode::Write {
                let now = fixture.visible_commits();
                let of_one = now.iter().filter(|now| now.commit.change_id == one.change_id);
                let (solution, third): (Vec<_>, Vec<_>) =
                    of_one.partition(|now| now.commit.commit == found.id.as_str());
                assert_eq!((solution.len(), third.len()), (1, 1));
                assert_eq!(fixture.tree_text(&solution[0].commit)["g"].as_bytes(), G_BOTH);
                assert_eq!(fixture.description(&third[0].commit), "third");
                assert_eq!(fixture.parents_of(&third[0].commit), [found.id.as_str()]);
            }
        }
    }

    #[test]
    fn a_stack_rewritten_in_two_places_becomes_one_stack() {
        let Stack { fixture, lower, upper, .. } = stack();
        let on = ChangeChoices { parents_of: Some(&upper.commit), ..plain(&upper) };
        // The order of the request does not matter.
        for changes in [[plain(&lower), on], [on, plain(&lower)]] {
            let found = all_converged(&fixture, &changes, ConvergeMode::DryRun);
            let of = |id: &str| {
                found.changes.iter().find(|one| one.change.change_id == id).expect("listed")
            };
            assert_eq!(of(&lower.change_id).change.over, Vec::<String>::new());
            assert_eq!(of(&upper.change_id).change.over, [lower.change_id.as_str()]);
            assert_eq!(of(&lower.change_id).solution.conflicts, ["g"]);
        }
        let _ = all_converged(&fixture, &[plain(&lower), on], ConvergeMode::Write);
        let (low, _) = held(&fixture, &lower);
        let (up, _) = held(&fixture, &upper);
        assert_eq!(fixture.parents_of(&up), [low.commit]);
    }

    /// The newest commit is a copy of the change below, and no commit descends from it.
    #[test]
    fn a_change_is_listed_before_the_change_that_it_descends_from() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G)]);
        let lower = fixture.commit_on(&[&base], "lower", &[("g", G_FIRST)]);
        let upper = fixture.commit_on(&[&lower], "upper", &[("g", G_BOTH)]);
        fixture.divergent_copy(&upper, &[&lower], "upper copy");
        fixture.divergent_copy(&lower, &[&base], "lower copy");
        let listed = list(&fixture, &[]);
        let ids: Vec<&str> = listed.changes.iter().map(|one| one.change_id.as_str()).collect();
        assert_eq!(ids, [upper.change_id.as_str(), lower.change_id.as_str()]);
    }

    /// The conflicts of each change of `found` that come from a change below, each with the ID
    /// of that change.
    fn inherited(found: &ConvergedAll) -> Vec<Vec<(&str, &str)>> {
        fn pair(one: &InheritedConflict) -> (&str, &str) {
            (one.path.as_str(), &one.from)
        }
        found.changes.iter().map(|one| one.inherited.iter().map(pair).collect()).collect()
    }

    fn own(found: &ConvergedAll) -> Vec<Vec<&str>> {
        found.changes.iter().map(|one| one.own_conflicts().map(|p| p.as_str()).collect()).collect()
    }

    #[test]
    fn a_conflict_that_a_change_below_holds_too_is_inherited() {
        let Stack { fixture, lower, upper, upper_copy } = stack();
        for copy in [&upper, &upper_copy] {
            let on = ChangeChoices { parents_of: Some(&copy.commit), ..plain(&upper) };
            let found = all_converged(&fixture, &[on, plain(&lower)], ConvergeMode::DryRun);
            assert_eq!(found.changes[0].solution.conflicts, ["g", "h"]);
            assert_eq!(inherited(&found), [vec![("g", lower.change_id.as_str())], vec![]]);
            assert_eq!(own(&found), [["h"], ["g"]]);
        }
    }

    /// The parents of the merge below give the sides of its conflict their order, and the copies
    /// of the change above give theirs. The sides are the same, so a fix below clears both.
    #[test]
    fn a_conflict_with_its_sides_in_a_different_order_is_inherited() {
        let [x, y]: [&[u8]; 2] = [b"x\n", b"y\n"];
        for reversed in [false, true] {
            let fixture = Fixture::new();
            let base = fixture.commit_on(&[], "base", &[("g", b"1\n")]);
            let mut parents =
                [x, y].map(|text| fixture.commit_on(&[&base], "side", &[("g", text)]));
            if reversed {
                parents.reverse();
            }
            let parents = [&parents[0], &parents[1]];
            let lower = fixture.commit_merged(&parents, "lower", &[]);
            let upper = fixture.commit_on(&[&lower], "upper", &[("g", b"1\n")]);
            let _ = fixture.diverge(
                &upper,
                &[(&[&lower], "upper", &[("g", x)]), (&[&lower], "upper", &[("g", y)])],
            );
            fixture.divergent_copy(&lower, &parents, "lower copy");
            let text = DescriptionChoice::Text("lower\n");
            let low = ChangeChoices { description: Some(text), ..plain(&lower) };
            let changes = [plain(&upper), low];
            let found = all_converged(&fixture, &changes, ConvergeMode::DryRun);
            let expected = [vec![("g", lower.change_id.as_str())], vec![]];
            assert_eq!(inherited(&found), expected, "reversed: {reversed}");
            assert_eq!(own(&found), [vec![], vec!["g"]], "reversed: {reversed}");

            let files = [merged("g", b"fixed\n")];
            let fixed = [plain(&upper), ChangeChoices { files: &files, ..low }];
            let found = all_converged(&fixture, &fixed, ConvergeMode::DryRun);
            assert_eq!(own(&found), [vec![""; 0], vec![]], "reversed: {reversed}");
        }
    }

    /// Two changes side by side hold one conflict each. A fix in one does nothing for the other.
    #[test]
    fn the_same_conflict_in_a_change_that_is_not_below_is_not_inherited() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", b"1\n")]);
        let [one, other] =
            ["one", "other"].map(|text| fixture.commit_on(&[&base], text, &[("g", b"1\n")]));
        for change in [&one, &other] {
            let text = fixture.description(change);
            let _ = fixture.diverge(
                change,
                &[(&[&base], &text, &[("g", b"x\n")]), (&[&base], &text, &[("g", b"y\n")])],
            );
        }
        let found = all_converged(&fixture, &[plain(&one), plain(&other)], ConvergeMode::DryRun);
        assert_eq!(inherited(&found), [vec![], vec![]]);
        assert_eq!(own(&found), [["g"], ["g"]]);
    }

    /// The change above edits the conflicted file, so its conflict is another one.
    #[test]
    fn a_conflict_with_an_edit_of_the_change_above_is_its_own() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G)]);
        let lower = fixture.commit_on(&[&base], "lower", &[("g", G)]);
        let upper = fixture.commit_on(&[&base], "upper", &[("g", G)]);
        let [x, y]: [&[u8]; 2] = [b"x\nb\nc\nd\ne\n", b"y\nb\nc\nd\ne\n"];
        let lowers = fixture
            .diverge(&lower, &[(&[&base], "lower", &[("g", x)]), (&[&base], "lower", &[("g", y)])]);
        let [x, y]: [&[u8]; 2] = [b"x\nb\nc\nd\nE\n", b"y\nb\nc\nd\nE\n"];
        let uppers = fixture.diverge(
            &upper,
            &[(&[&lowers[0]], "upper", &[("g", x)]), (&[&lowers[1]], "upper", &[("g", y)])],
        );
        let on = ChangeChoices { parents_of: Some(&uppers[0].commit), ..plain(&upper) };
        let found = all_converged(&fixture, &[plain(&lower), on], ConvergeMode::DryRun);
        assert_eq!(inherited(&found), [vec![], vec![]]);
        assert_eq!(own(&found), [["g"], ["g"]]);
    }

    #[test]
    fn the_fixes_of_a_stack_are_the_files_that_its_commits_hold() {
        let Stack { fixture, lower, upper, .. } = stack();
        let low_files = [merged("g", b"A and z\nb\nc\nd\ne\n")];
        let low = ChangeChoices { files: &low_files, ..plain(&lower) };
        let on = ChangeChoices { parents_of: Some(&upper.commit), ..plain(&upper) };
        let seen = all_converged(&fixture, &[low, on], ConvergeMode::DryRun);
        // The fix below reaches the commit above, which has its own conflict alone.
        assert_eq!(seen.changes[0].solution.conflicts, Vec::<camino::Utf8PathBuf>::new());
        assert_eq!(seen.changes[1].solution.conflicts, ["h"]);
        // The user edits a line of `g` next to the fix below, as the commit above shows it.
        let up_files = [merged("h", b"one and two\n"), merged("g", b"A and z\nB\nc\nd\ne\n")];
        let on = ChangeChoices { files: &up_files, ..on };
        let mode = ConvergeMode::WriteAt(&seen.rewrite.operation);
        let found = all_converged(&fixture, &[low, on], mode);
        assert!(found.changes.iter().all(|one| one.solution.conflicts.is_empty()));
        assert_eq!(held(&fixture, &lower).1["g"], "A and z\nb\nc\nd\ne\n");
        let (_, text) = held(&fixture, &upper);
        assert_eq!(text["g"], "A and z\nB\nc\nd\ne\n");
        assert_eq!(text["h"], "one and two\n");
    }

    #[test]
    fn a_change_that_needs_a_choice_stops_the_write_of_all() {
        let Stack { fixture, lower, upper, upper_copy } = stack();
        let operations = fixture.operation_count();
        // The copies of `upper` are on two copies of `lower`.
        let outcome = all(&fixture, &[plain(&lower), plain(&upper)], ConvergeMode::Write);
        assert_eq!(outcome.expect("no error"), None);
        assert_eq!(visible(&fixture, &upper), sorted(&[&upper, &upper_copy]));
        assert_eq!(visible(&fixture, &lower).len(), 2);
        assert_eq!(fixture.operation_count(), operations);
    }

    #[test]
    fn a_change_that_is_not_divergent_stops_the_write_of_all() {
        let Two { fixture, base, first, last } = two(Fixture::new(), ["one", "one"]);
        let outcome = all(&fixture, &[plain(&first), plain(&base)], ConvergeMode::Write);
        assert_eq!(outcome.expect("no error"), None);
        assert_eq!(visible(&fixture, &first), sorted(&[&first, &last]));
    }

    #[test]
    fn changes_that_descend_from_each_other_are_refused() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", G)]);
        let one = fixture.commit_on(&[&base], "one", &[("g", G)]);
        let other = fixture.commit_on(&[&one], "other", &[("g", G)]);
        let turned = fixture.divergent_copy(&other, &[&base], "other");
        fixture.divergent_copy(&one, &[&turned], "one");
        // Both have a copy on `base`.
        let changes = [&one, &turned]
            .map(|commit| ChangeChoices { parents_of: Some(&commit.commit), ..plain(commit) });
        // The list has no order for them, and still shows both.
        let listed = list(&fixture, &[]);
        let mut ids: Vec<&str> = listed.changes.iter().map(|one| one.change_id.as_str()).collect();
        ids.sort_unstable();
        let mut both = [one.change_id.as_str(), other.change_id.as_str()];
        both.sort_unstable();
        assert_eq!(ids, both);
        let operations = fixture.operation_count();
        let refused = all(&fixture, &changes, ConvergeMode::Write);
        let Err(VcsError::Backend { source, .. }) = refused else { panic!("{refused:?}") };
        assert!(matches!(source.downcast_ref(), Some(JjError::CrossedChanges(_))), "{source}");
        assert_eq!(fixture.operation_count(), operations);
    }

    #[test]
    fn a_write_of_all_after_another_operation_is_refused() {
        let Two { fixture, base, first, last } = two(Fixture::new(), ["one", "one"]);
        let seen = all_converged(&fixture, &[plain(&first)], ConvergeMode::DryRun);
        fixture.commit_on(&[&base], "between", &[("g", G)]);
        let mode = ConvergeMode::WriteAt(&seen.rewrite.operation);
        let refused = all(&fixture, &[plain(&first)], mode);
        let Err(VcsError::Backend { source, .. }) = refused else { panic!("{refused:?}") };
        assert!(matches!(source.downcast_ref(), Some(JjError::ChangedSincePreview(_))));
        assert_eq!(visible(&fixture, &first), sorted(&[&first, &last]));
    }
}
