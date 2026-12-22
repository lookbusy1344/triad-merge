//! `converge` end to end (spec §7.5.7): what it prints, its exit codes, and what it writes.

use crate::jj_native::{CONFLICTS, ERROR, RESOLVED, outcome, triad};

#[test]
fn converge_in_a_git_repository_says_it_needs_jj() {
    let fixture = vcs_git::testing::Fixture::new();
    fixture.commit("one", &[("a.txt", b"a\n")]);
    for form in [&["converge", "--list"][..], &["converge", "--headless"], &["converge"]] {
        assert_eq!(
            outcome(&triad(fixture.root(), form)),
            (
                Some(ERROR),
                String::new(),
                "triad-merge: converge needs a jj repository\n".to_owned()
            )
        );
    }
}

mod jj_repo {
    use serde_json::{Value, json};
    use vcs_jj::testing::{Committed, Fixture};

    use super::*;

    const SHORT: usize = 8;

    fn short(id: &str) -> &str {
        &id[..SHORT]
    }

    /// A change on `base` whose copies `x` and `y` have these descriptions and these
    /// versions of `g`.
    struct Copies {
        fixture: Fixture,
        base: Committed,
        x: Committed,
        y: Committed,
    }

    fn copies([x, y]: [(&str, &[u8]); 2]) -> Copies {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", b"a\nb\nc\nd\ne\n")]);
        let one = fixture.commit_on(&[&base], "one\n", &[("g", b"a\nb\nc\nd\ne\n")]);
        let mut both = fixture
            .diverge(&one, &[(&[&base], x.0, &[("g", x.1)]), (&[&base], y.0, &[("g", y.1)])]);
        let y = both.remove(1);
        let x = both.remove(0);
        Copies { fixture, base, x, y }
    }

    const FIRST: &[u8] = b"A\nb\nc\nd\ne\n";
    const LAST: &[u8] = b"a\nb\nc\nd\nE\n";

    /// Copies that merge to one tree and agree on the description.
    fn solvable() -> Copies {
        copies([("one\n", FIRST), ("one\n", LAST)])
    }

    /// Copies that need a description.
    fn undescribed() -> Copies {
        copies([("two\n", FIRST), ("three\n\nmore\n", LAST)])
    }

    fn run(fixture: &Fixture, args: &[&str]) -> (Option<i32>, String, String) {
        outcome(&triad(fixture.root(), &[&["converge"], args].concat()))
    }

    fn json(text: &str) -> Value {
        serde_json::from_str(text).expect("JSON")
    }

    /// The one visible commit of `commit`'s change.
    fn solution(fixture: &Fixture, commit: &Committed) -> Committed {
        let mut found: Vec<Committed> = fixture
            .visible_commits()
            .into_iter()
            .map(|one| one.commit)
            .filter(|one| one.change_id == commit.change_id)
            .collect();
        assert_eq!(found.len(), 1, "{found:?}");
        found.remove(0)
    }

    #[test]
    fn the_list_names_each_copy_and_the_values_that_need_a_choice() {
        let Copies { fixture, x, y, .. } = undescribed();
        fixture.set_bookmark("topic", &x);
        fixture.edit(&y);
        fixture.check_out_to_disk();
        let expected = format!(
            "{} 2 copies\n  {} @ three\n  {} topic two\n  needs a choice: description\n",
            short(&x.change_id),
            short(&y.commit),
            short(&x.commit)
        );
        assert_eq!(run(&fixture, &["--list"]), (Some(CONFLICTS), expected, String::new()));
    }

    #[test]
    fn the_list_marks_a_conflicted_copy_and_gives_each_copy_that_is_left_out() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", b"a\n")]);
        let left = fixture.commit_on(&[&base], "left", &[("g", b"l\n")]);
        let right = fixture.commit_on(&[&base], "right", &[("g", b"r\n")]);
        let merge = fixture.commit_merged(&[&left, &right], "merge", &[]);
        let second = fixture.divergent_copy(&merge, &[&base], "merge");
        let third = fixture.divergent_copy(&merge, &[&base], "third");
        let revset = format!("{} | {}", merge.commit, second.commit);
        let (code, out, err) = run(&fixture, &["--list", "-r", &revset]);
        assert_eq!((code, err.as_str()), (Some(CONFLICTS), ""));
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], format!("{} 2 copies", short(&merge.change_id)));
        assert!(lines.contains(&format!("  {} merge (conflict)", short(&merge.commit)).as_str()));
        assert!(lines.contains(&format!("  {} merge", short(&second.commit)).as_str()), "{out}");
        assert_eq!(
            lines.last().copied(),
            Some(format!("  {} is not in the revset", short(&third.commit)).as_str())
        );
    }

    #[test]
    fn with_no_change_listed_each_form_names_the_skipped_copy_and_exits_0() {
        let Copies { fixture, x, .. } = solvable();
        fixture.set_tag("released", &x);
        let expected = format!(
            "no divergent changes\nskipped {}: {} is immutable\n",
            short(&x.change_id),
            short(&x.commit)
        );
        for form in [&["--list"][..], &["--headless"], &[]] {
            assert_eq!(
                run(&fixture, form),
                (Some(RESOLVED), expected.clone(), String::new()),
                "{form:?}"
            );
        }
        let (code, out, _) = run(&fixture, &["--headless", "--json"]);
        let report = json(&out);
        assert_eq!(code, Some(RESOLVED));
        assert_eq!(
            report,
            json!({
                "operation": fixture.operation_ids()[0],
                "change": null,
                "solution": null,
                "rewritten": [],
                "written": false,
                "stale": false,
                "skipped": [
                    {"change_id": x.change_id, "commit": x.commit, "reason": "immutable"}
                ],
            })
        );
    }

    #[test]
    fn the_json_of_a_converge_names_why_the_revset_leaves_no_change() {
        let Copies { fixture, x, y, .. } = solvable();
        let one = ["--headless", "--json", "-r", &x.commit];
        let (code, out, _) = run(&fixture, &one);
        assert_eq!(code, Some(RESOLVED));
        assert_eq!(
            json(&out)["skipped"],
            json!([{"change_id": x.change_id, "commit": y.commit, "reason": "revset"}])
        );
        let (_, out, _) = run(&fixture, &["--headless", "--json"]);
        assert_eq!(json(&out)["skipped"], json!([]));
    }

    #[test]
    fn a_dry_run_gives_the_report_of_the_write_and_changes_nothing() {
        let Copies { fixture, x, y, .. } = solvable();
        let child = fixture.commit_on(&[&x], "child", &[("g", b"a\nb\nc\nd\nZ\n")]);
        let operations = fixture.operation_count();
        let (code, dry, err) = run(&fixture, &["--headless", "--dry-run"]);
        assert_eq!((code, err.as_str()), (Some(RESOLVED), ""), "{dry}");
        assert_eq!(fixture.operation_count(), operations);
        let head = format!("would converge 2 copies of {} into ", short(&x.change_id));
        assert!(dry.starts_with(&head), "{dry}");
        assert_eq!(fixture.latest(&child).commit, child.commit);

        let (code, out, err) = run(&fixture, &["--headless"]);
        assert_eq!((code, err.as_str()), (Some(RESOLVED), ""), "{out}");
        let written = solution(&fixture, &x);
        assert_ne!(written.commit, y.commit);
        // The child gives the last line `Z`, and the copy `y` gives it `E`.
        assert_eq!(
            out,
            format!(
                "converged 2 copies of {} into {}\n  {}: none -> g\n",
                short(&x.change_id),
                short(&written.commit),
                short(&child.change_id)
            )
        );
        assert_eq!(dry.lines().nth(1), out.lines().nth(1));
    }

    #[test]
    fn a_conflict_in_the_solution_is_listed_and_exits_1() {
        let Copies { fixture, x, .. } =
            copies([("one\n", b"a\nb\nX\nd\ne\n"), ("one\n", b"a\nb\nY\nd\ne\n")]);
        let (code, out, err) = run(&fixture, &["--headless"]);
        let written = solution(&fixture, &x);
        assert_eq!(
            (code, out, err),
            (
                Some(CONFLICTS),
                format!(
                    "converged 2 copies of {} into {}\n  conflict in g\n",
                    short(&x.change_id),
                    short(&written.commit)
                ),
                String::new()
            )
        );
    }

    #[test]
    fn a_value_without_a_choice_is_refused_with_its_flags_and_the_values_of_the_copies() {
        let Copies { fixture, x, y, .. } = undescribed();
        let operations = fixture.operation_count();
        let expected = format!(
            "triad-merge: {} needs a choice: description (--description-of or -m)\n\
             \x20 {} description: three\n\
             \n\
             \x20   more\n\
             \x20 {} description: two\n",
            short(&x.change_id),
            short(&y.commit),
            short(&x.commit)
        );
        assert_eq!(run(&fixture, &["--headless"]), (Some(ERROR), String::new(), expected));
        let (code, out, err) = run(&fixture, &["--headless", "--json"]);
        assert_eq!((code, err.as_str()), (Some(ERROR), ""));
        let report = json(&out);
        assert_eq!(report["solution"], Value::Null);
        assert_eq!(report["written"], false);
        assert_eq!(report["change"]["needs"], json!(["description"]));
        assert_eq!(report["change"]["change_id"], x.change_id.as_str());
        assert_eq!(fixture.operation_count(), operations);
    }

    #[test]
    fn copies_of_a_fetch_name_the_flag_of_each_open_value() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", FIRST)]);
        let p = fixture.commit_on(&[&base], "p", &[("g", FIRST)]);
        let copies = fixture.fetch_copies(&[
            (&[&base], "one\n", &[("g", FIRST)]),
            (&[&p], "two\n", &[("g", LAST)]),
        ]);
        let (code, _, err) = run(&fixture, &["--headless", "-m", "both"]);
        assert_eq!(code, Some(ERROR));
        let lines: Vec<&str> = err.lines().collect();
        assert_eq!(
            lines,
            [
                format!(
                    "triad-merge: {} needs a choice: parents (--parents-of)",
                    short(&copies[0].change_id)
                ),
                format!("  {} parents: {} p", short(&copies[1].commit), short(&p.commit)),
                format!("  {} parents: {} base", short(&copies[0].commit), short(&base.commit)),
            ]
        );
    }

    #[test]
    fn the_choices_go_into_the_solution() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", FIRST)]);
        let p = fixture.commit_on(&[&base], "p", &[("g", FIRST)]);
        let copies = fixture.fetch_copies(&[
            (&[&base], "one\n", &[("g", FIRST)]),
            (&[&p], "two\n", &[("g", FIRST)]),
        ]);
        let [one, two] = [&copies[0].commit, &copies[1].commit];
        let args = [
            "--headless",
            "--json",
            "--parents-of",
            two,
            "--description-of",
            one,
            "--author-of",
            one,
        ];
        let (code, out, err) = run(&fixture, &args);
        assert_eq!((code, err.as_str()), (Some(RESOLVED), ""), "{out}");
        let written = solution(&fixture, &copies[0]);
        let report = json(&out);
        assert_eq!(report["written"], true);
        assert_eq!(report["stale"], false);
        assert_eq!(report["rewritten"], json!([]));
        let solution = &report["solution"];
        assert_eq!(solution["commit"], written.commit.as_str());
        assert_eq!(solution["description"], "one\n");
        assert_eq!(solution["parents"], json!([p.commit]));
        assert_eq!(solution["conflicts"], json!([]));
        assert_eq!(fixture.parents_of(&written), [p.commit]);
    }

    #[test]
    fn a_different_author_needs_a_choice() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", FIRST)]);
        let copies = fixture.fetch_copies(&[
            (&[&base], "one\n", &[("g", FIRST)]),
            (&[&base], "one\n", &[("g", LAST)]),
        ]);
        let _first = fixture.reauthor(&copies[0], "First", "first@example.com");
        let other = fixture.reauthor(&copies[1], "Other", "other@example.com");
        let (code, _, err) = run(&fixture, &["--headless"]);
        assert_eq!(code, Some(ERROR));
        let lines: Vec<&str> = err.lines().collect();
        let change = short(&other.change_id);
        assert_eq!(lines[0], format!("triad-merge: {change} needs a choice: author (--author-of)"));
        let name = format!("  {} author: Other <other@example.com> ", short(&other.commit));
        assert!(lines[1..].iter().any(|line| line.starts_with(&name)), "{err}");
        let (code, out, _) = run(&fixture, &["--headless", "--json", "--author-of", &other.commit]);
        assert_eq!(code, Some(RESOLVED), "{out}");
        assert_eq!(json(&out)["solution"]["author"]["name"], "Other");
    }

    /// jj ends each description with a line end, so a message equals the same text in a copy.
    #[test]
    fn a_message_is_the_description_with_the_line_end_that_jj_gives_it() {
        let Copies { fixture, .. } = undescribed();
        let (code, out, _) = run(&fixture, &["--headless", "--json", "-m", "both"]);
        assert_eq!(code, Some(RESOLVED), "{out}");
        assert_eq!(json(&out)["solution"]["description"], "both\n");
    }

    #[test]
    fn several_changes_are_refused_and_a_revset_takes_one() {
        let Copies { fixture, base, x, .. } = solvable();
        let other = fixture.commit_on(&[&base], "other", &[]);
        fixture.divergent_copy(&other, &[&base], "other");
        let (code, out, err) = run(&fixture, &["--headless"]);
        assert_eq!((code, out.as_str()), (Some(ERROR), ""));
        assert!(
            err.contains("2 changes are divergent; name one with -r 'change_id(CHANGE)': "),
            "{err}"
        );
        assert!(err.contains(&x.change_id) && err.contains(&other.change_id), "{err}");
        let revset = format!("change_id({})", x.change_id);
        let (code, out, _) = run(&fixture, &["--headless", "-r", &revset]);
        assert_eq!(code, Some(RESOLVED), "{out}");
        solution(&fixture, &x);
    }

    #[test]
    fn the_json_list_gives_full_ids_and_what_each_copy_can_give() {
        let fixture = Fixture::new();
        let base = fixture.commit_on(&[], "base", &[("g", FIRST)]);
        let lower = fixture.commit_on(&[&base], "one\n", &[("g", FIRST)]);
        let upper = fixture.divergent_copy(&lower, &[&lower], "one\n");
        fixture.set_bookmark("topic", &upper);
        let (code, out, _) = run(&fixture, &["--list", "--json"]);
        assert_eq!(code, Some(CONFLICTS));
        let report = json(&out);
        assert_eq!(report["operation"], fixture.operation_ids()[0].as_str());
        assert_eq!(report["skipped"], json!([]));
        let change = &report["changes"][0];
        assert_eq!(change["change_id"], lower.change_id.as_str());
        assert_eq!(change["outside"], json!([]));
        // The token of --listed-at: the operation at 8 characters, and a digest.
        let listing = change["listing"].as_str().expect("a token");
        let (operation, digest) = listing.split_once('-').expect("two parts");
        assert_eq!(operation, short(&fixture.operation_ids()[0]));
        assert_eq!(digest.len(), 16);
        // The upper copy comes first, and its parents hold the lower one.
        let brief = |copy: &Value| {
            json!([
                copy["commit"],
                copy["bookmarks"],
                copy["parents"],
                copy["parents_allowed"],
                copy["working_copy"],
                copy["description"],
                copy["conflicts"],
            ])
        };
        assert_eq!(
            brief(&change["copies"][0]),
            json!([upper.commit, ["topic"], [lower.commit], false, false, "one\n", []])
        );
        assert_eq!(
            brief(&change["copies"][1]),
            json!([lower.commit, [], [base.commit], true, false, "one\n", []])
        );
        let author = &change["copies"][0]["author"];
        assert!(author["name"].is_string() && author["email"].is_string(), "{author}");
        let time = author["timestamp"].as_str().expect("a time");
        assert!(time.contains('T'), "{time}");
        // Without --list, --json prints the same object.
        assert_eq!(json(&run(&fixture, &["--json"]).1), report);
    }

    #[test]
    fn the_json_list_names_why_a_copy_is_left_out() {
        let Copies { fixture, x, y, .. } = solvable();
        fixture.set_tag("released", &x);
        let (code, out, _) = run(&fixture, &["--json"]);
        assert_eq!(code, Some(RESOLVED));
        assert_eq!(
            json(&out)["skipped"],
            json!([{"change_id": x.change_id, "commit": x.commit, "reason": "immutable"}])
        );
        let (_, out, _) = run(&fixture, &["--json", "-r", &y.commit, "-r", &y.commit]);
        assert_eq!(json(&out)["skipped"][0]["reason"], "immutable");
    }
}
