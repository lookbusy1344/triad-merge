//! The number that jj gives each copy of a divergent change, in the line origins (spec §7.3).

use camino::Utf8Path;
use vcs::{CommitId, Divergence, Repository as _};
use vcs_jj::JjRepository;
use vcs_jj::testing::{Committed, Fixture};

const PATH: &str = "g";

fn divergence(repo: &JjRepository, commit: &Committed) -> Option<Divergence> {
    repo.describe(&CommitId::new(commit.commit.clone())).expect("the commit is read").divergence
}

/// The commit that jj finds for `CHANGE/number`.
fn numbered(repo: &JjRepository, change: &str, number: usize) -> String {
    let found = repo.commits(&format!("{change}/{number}")).expect("jj finds the copy");
    found[0].as_str().to_owned()
}

/// `divergence` gives the number by which jj finds `commit`.
pub fn assert_numbered(repo: &JjRepository, commit: &Committed, divergence: Option<Divergence>) {
    let Some(Divergence::Copy(number)) = divergence else {
        panic!("{} is a copy of a divergent change: {divergence:?}", commit.commit);
    };
    assert_eq!(numbered(repo, &commit.change_id, number), commit.commit);
}

#[test]
fn each_line_of_a_divergent_change_names_the_copy_that_jj_numbers() {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[(PATH, b"a\nb\n")]);
    let one = fixture.commit_on(&[&base], "one", &[(PATH, b"a\nB\n")]);
    let copies = fixture.diverge(
        &one,
        &[(&[&base], "two", &[(PATH, b"a\nX\n")]), (&[&base], "three", &[(PATH, b"a\nY\n")])],
    );
    let repo = fixture.open();
    let mut numbers = Vec::new();
    for copy in &copies {
        let annotation = repo
            .annotate(Utf8Path::new(PATH), &CommitId::new(copy.commit.clone()))
            .expect("the annotation succeeds")
            .expect("the file exists");
        assert_eq!(annotation.origin(0).expect("an origin").divergence, None, "from base");
        let Some(Divergence::Copy(number)) = annotation.origin(1).expect("an origin").divergence
        else {
            panic!("the line is from a copy: {annotation:?}");
        };
        assert_eq!(numbered(&repo, &copy.change_id, number), copy.commit);
        numbers.push(number);
    }
    assert_ne!(numbers[0], numbers[1]);
    assert_eq!(divergence(&repo, &one), Some(Divergence::Hidden), "the commit the copies replace");
}

#[test]
fn an_old_version_of_a_change_with_one_visible_commit_is_not_divergent() {
    let fixture = Fixture::new();
    let one = fixture.commit("one", &[(PATH, b"a\n")]);
    let latest = fixture.amend(&one, &[(PATH, b"b\n")]);
    let repo = fixture.open();
    assert_eq!(divergence(&repo, &one), None);
    assert_eq!(divergence(&repo, &latest), None);
}

#[test]
fn a_commit_that_a_rewrite_replaced_is_hidden_and_a_visible_one_is_not() {
    let fixture = Fixture::new();
    let base = fixture.commit_on(&[], "base", &[(PATH, b"a\n")]);
    let old = fixture.commit_on(&[&base], "old", &[(PATH, b"b\n")]);
    let latest = fixture.amend(&old, &[(PATH, b"c\n")]);
    let split = fixture.commit_on(&[&base], "split", &[(PATH, b"d\n")]);
    let copies = fixture.diverge(
        &split,
        &[(&[&base], "two", &[(PATH, b"e\n")]), (&[&base], "three", &[(PATH, b"f\n")])],
    );
    let repo = fixture.open();
    let hidden = |commit: &Committed| {
        repo.describe(&CommitId::new(commit.commit.clone())).expect("the commit is read").hidden
    };
    assert_eq!([&old, &split].map(hidden), [true, true]);
    assert_eq!([&base, &latest, &copies[0], &copies[1]].map(hidden), [false; 4]);
    let named = repo.commits(&old.change_id).expect("the change ID resolves");
    assert_eq!(named, [CommitId::new(latest.commit)], "the change ID names the new commit");
}
