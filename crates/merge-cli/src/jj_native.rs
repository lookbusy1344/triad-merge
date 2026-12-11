//! Reports of the jj-native commands (spec §7.5).

use std::fmt::Write as _;

use camino::Utf8Path;
use merge_session::jj_native::stays;
use merge_session::jj_native::{
    AbsorbHunk, Absorbed, CommitEffect, Evolog, FileVersion, Goes, Origin, Rewrite, SHORT_ID,
    StackCommit, Stay, VersionState,
};
use serde_json::json;
use vcs::IdKind;

use crate::ExitCode;

/// What `stack` prints when no commit is conflicted.
pub const NO_CONFLICTED_COMMITS: &str = "no conflicted commits\n";

/// `stack`'s report: each commit, children first, with its change, commit and summary on one
/// line and its conflicted paths below; or as JSON. 0 when nothing is conflicted, else 1.
///
/// # Errors
///
/// [`serde_json::Error`] when the JSON cannot be written.
pub fn stack_report(
    commits: &[StackCommit],
    json: bool,
) -> Result<(String, ExitCode), serde_json::Error> {
    let code = if commits.is_empty() { ExitCode::Resolved } else { ExitCode::Conflicts };
    if json {
        let listed: Vec<_> = commits
            .iter()
            .map(|commit| {
                json!({
                    "commit": commit.id.as_str(),
                    "change_id": commit.change.change_id,
                    "summary": commit.change.summary,
                    "paths": commit.paths.iter().map(|p| json!({
                        "path": p.path.as_str(),
                        "inherited": p.inherited(),
                        "origin": match &p.origin {
                            Origin::Listed(origin) => Some(origin.as_str()),
                            Origin::Here | Origin::Unlisted => None,
                        },
                        "untouched": p.untouched,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        return Ok((format!("{}\n", serde_json::to_string_pretty(&listed)?), code));
    }
    if commits.is_empty() {
        return Ok((NO_CONFLICTED_COMMITS.to_owned(), code));
    }
    let mut text = String::new();
    for commit in commits {
        let heading = [
            Some(commit.change.id(IdKind::Change)),
            Some(commit.change.id(IdKind::Commit)),
            commit.change.summary.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        line(&mut text, format_args!("{heading}"));
        for p in &commit.paths {
            let mark = if p.inherited() { " (inherited)" } else { "" };
            line(&mut text, format_args!("  {}{mark}", p.path));
        }
    }
    Ok((text, code))
}

/// What a write into a commit did, or on a dry run would do: one line for the commit, then
/// one per rebased descendant with its conflicted paths before and after.
#[must_use]
pub fn rewrite_report(path: &Utf8Path, rewrite: &Rewrite, dry_run: bool) -> String {
    let change = rewrite.target.id(IdKind::Change);
    let verb = match (rewrite.resolved, dry_run) {
        (true, false) => "resolved",
        (false, false) => "saved with conflicts",
        (true, true) => "would resolve",
        (false, true) => "would save with conflicts",
    };
    let heading = if rewrite.written || dry_run {
        format!("{verb} {path} in {change}\n")
    } else {
        format!("{path} in {change} is unchanged\n")
    };
    let mut text = heading;
    descendant_lines(&mut text, &rewrite.rewritten);
    stale_line(&mut text, rewrite);
    text
}

/// What a stale working copy after a written rewrite needs.
pub(crate) const STALE_WORKING_COPY: &str =
    "the working copy is stale; run jj workspace update-stale";

/// [`STALE_WORKING_COPY`] after a rewrite that left the working copy stale; nothing when it
/// is fresh.
fn stale_line(text: &mut String, rewrite: &Rewrite) {
    if rewrite.stale {
        line(text, format_args!("{STALE_WORKING_COPY}"));
    }
}

/// One line per descendant: its change and its conflicted paths before and after.
fn descendant_lines(text: &mut String, descendants: &[CommitEffect]) {
    for d in descendants {
        let change = d.change.id(IdKind::Change);
        line(text, format_args!("  {change}: {} -> {}", list(&d.before), list(&d.after)));
    }
}

/// `paths` joined by commas, or `none`.
fn list(paths: &[camino::Utf8PathBuf]) -> String {
    if paths.is_empty() {
        "none".to_owned()
    } else {
        paths
            .iter()
            .map(camino::Utf8PathBuf::as_path)
            .map(Utf8Path::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// `time` in its own offset, RFC 3339; in UTC when the offset is out of jiff's range, and
/// seconds since the epoch when the time is.
fn rfc3339(time: vcs::Timestamp) -> String {
    let Ok(instant) = jiff::Timestamp::from_second(time.seconds) else {
        return time.seconds.to_string();
    };
    jiff::tz::Offset::from_seconds(time.offset_seconds).map_or_else(
        |_| instant.to_string(),
        |offset| instant.to_zoned_datetime(offset.to_time_zone()).strftime(RFC_3339).to_string(),
    )
}

/// RFC 3339 to the second, with a numeric offset.
const RFC_3339: &str = "%Y-%m-%dT%H:%M:%S%:z";

/// `history`'s report: one line per version, newest first: the operation's short ID, its
/// time and description, and a mark when the file is not a file there; or as JSON.
///
/// # Errors
///
/// [`serde_json::Error`] when the JSON cannot be written.
pub fn history_report(
    path: &Utf8Path,
    versions: &[FileVersion],
    json: bool,
) -> Result<String, serde_json::Error> {
    let state = |state| match state {
        VersionState::File => "file",
        VersionState::Conflict => "conflict",
        VersionState::Absent => "absent",
        VersionState::Other => "other",
    };
    if json {
        let listed: Vec<_> = versions
            .iter()
            .map(|v| {
                json!({
                    "operation": v.operation,
                    "time": rfc3339(v.time),
                    "description": v.description,
                    "commit": v.commit.as_str(),
                    "state": state(v.state),
                })
            })
            .collect();
        return Ok(format!(
            "{}\n",
            serde_json::to_string_pretty(&json!({"path": path.as_str(), "versions": listed}))?
        ));
    }
    let mut text = String::new();
    for v in versions {
        let short: String = v.operation.chars().take(SHORT_ID).collect();
        let mark = match v.state {
            VersionState::File => String::new(),
            other => format!(" ({})", state(other)),
        };
        line(&mut text, format_args!("{short} {} {}{mark}", rfc3339(v.time), v.description));
    }
    Ok(text)
}

/// `evolog`'s report: one line per version, newest first: the commit's short ID, the
/// operation's short ID, its time and description, and a mark when the commit holds a
/// conflict; `-` for the operation and time of a version without one. Or as JSON.
///
/// # Errors
///
/// [`serde_json::Error`] when the JSON cannot be written.
pub fn evolog_report(evolog: &Evolog, json: bool) -> Result<String, serde_json::Error> {
    if json {
        let listed: Vec<_> = evolog
            .versions
            .iter()
            .map(|v| {
                let op = v.operation.as_ref();
                json!({
                    "commit": v.commit.as_str(),
                    "operation": op.map(|op| &op.id),
                    "time": op.map(|op| rfc3339(op.time)),
                    "description": op.map(|op| &op.description),
                    "conflicted": v.conflicted,
                })
            })
            .collect();
        return Ok(format!(
            "{}\n",
            serde_json::to_string_pretty(
                &json!({"change_id": evolog.change_id, "versions": listed})
            )?
        ));
    }
    let mut text = String::new();
    for v in &evolog.versions {
        let commit = v.short_commit();
        let mark = if v.conflicted { " (conflict)" } else { "" };
        match &v.operation {
            Some(op) => {
                let short: String = op.id.chars().take(SHORT_ID).collect();
                line(
                    &mut text,
                    format_args!("{commit} {short} {} {}{mark}", rfc3339(op.time), op.description),
                );
            }
            None => line(&mut text, format_args!("{commit} - -{mark}")),
        }
    }
    Ok(text)
}

/// `absorb`'s report: a listing first names the operation it read; then one line per hunk,
/// its number, path, line ranges and the commit it goes into or `stays`; then each skipped
/// path; with `apply`, a closing count and the rebased descendants. Or as JSON.
///
/// # Errors
///
/// [`serde_json::Error`] when the JSON cannot be written.
pub fn absorb_report(
    absorbed: &Absorbed,
    apply: bool,
    json: bool,
) -> Result<String, serde_json::Error> {
    let range = |r: &std::ops::Range<usize>| [r.start, r.end];
    if json {
        let hunks: Vec<_> = absorbed
            .hunks
            .iter()
            .map(|h| {
                json!({
                    "hunk": h.number,
                    "path": h.path.as_str(),
                    "left": range(&h.left),
                    "right": range(&h.right),
                    "target": h.target().map(|t| json!({"commit": t.commit, "change_id": t.change_id})),
                    "stays": stays_json(&h.goes),
                })
            })
            .collect();
        let skipped: Vec<_> = absorbed
            .skipped
            .iter()
            .map(|(path, reason)| json!({"path": path.as_str(), "reason": reason}))
            .collect();
        let value = json!({
            "operation": absorbed.operation,
            "hunks": hunks,
            "skipped": skipped,
            "written": absorbed.rewrite.written,
            "stale": absorbed.rewrite.stale,
        });
        return Ok(format!("{}\n", serde_json::to_string_pretty(&value)?));
    }
    let mut text = String::new();
    if !apply {
        let short: String = absorbed.operation.chars().take(SHORT_ID).collect();
        line(&mut text, format_args!("at operation {short}"));
    }
    for h in &absorbed.hunks {
        let goes = match &h.goes {
            Goes::Into(t) => format!("-> {} {}", t.id(IdKind::Change), t.id(IdKind::Commit)),
            Goes::Stays(stay) => stays(stay),
        };
        line(
            &mut text,
            format_args!(
                "{} {} left {}..{} right {}..{} {goes}",
                h.number, h.path, h.left.start, h.left.end, h.right.start, h.right.end
            ),
        );
    }
    for (path, reason) in &absorbed.skipped {
        line(&mut text, format_args!("skipped {path}: {reason}"));
    }
    if apply {
        let moved: Vec<&vcs::ChangeInfo> =
            absorbed.hunks.iter().filter_map(AbsorbHunk::target).collect();
        let mut commits: Vec<&str> = moved.iter().map(|t| t.commit.as_str()).collect();
        commits.sort_unstable();
        commits.dedup();
        line(
            &mut text,
            format_args!("absorbed {} hunks into {} commits", moved.len(), commits.len()),
        );
        descendant_lines(&mut text, &absorbed.rewrite.rewritten);
        stale_line(&mut text, &absorbed.rewrite);
    }
    Ok(text)
}

/// Why a hunk stays, as `absorb --json` gives it; null for a hunk that moves.
fn stays_json(goes: &Goes) -> serde_json::Value {
    let commit = |c: &vcs::ChangeInfo| json!({"commit": c.commit, "change_id": c.change_id});
    match goes {
        Goes::Into(_) => serde_json::Value::Null,
        Goes::Stays(Stay::NoCommit) => json!({"reason": "no-commit", "commit": null}),
        Goes::Stays(Stay::WouldConflict(c)) => {
            json!({"reason": "would-conflict", "commit": commit(c)})
        }
        Goes::Stays(Stay::Kept) => json!({"reason": "kept", "commit": null}),
    }
}

/// Append `args` and a newline to `text`.
fn line(text: &mut String, args: std::fmt::Arguments<'_>) {
    // Writing to a `String` cannot fail.
    let _ = writeln!(text, "{args}");
}

#[cfg(test)]
mod tests {
    use merge_session::jj_native::{ChangeVersion, CommitEffect, StackPath, VersionOperation};
    use vcs::ChangeInfo;

    use super::*;

    fn change(change_id: &str, summary: Option<&str>) -> ChangeInfo {
        ChangeInfo {
            commit: format!("c-{change_id}"),
            change_id: Some(change_id.to_owned()),
            summary: summary.map(str::to_owned),
            unique: vcs::UniquePrefixes::default(),
        }
    }

    fn listed() -> Vec<StackCommit> {
        vec![
            StackCommit {
                id: vcs::CommitId::new("aaaa".to_owned()),
                change_id: "kkkkkkkk".to_owned(),
                change: change("kkkk", Some("merge")),
                divergent: false,
                description: "merge\n".to_owned(),
                time: vcs::Timestamp { seconds: 0, offset_seconds: 0 },
                working_copy: false,
                paths: vec![StackPath {
                    path: "a.txt".into(),
                    origin: Origin::Here,
                    untouched: false,
                }],
            },
            StackCommit {
                id: vcs::CommitId::new("bbbb".to_owned()),
                change_id: "llllllll".to_owned(),
                change: change("llll", None),
                divergent: false,
                description: String::new(),
                time: vcs::Timestamp { seconds: 0, offset_seconds: 0 },
                working_copy: false,
                paths: vec![
                    StackPath {
                        path: "a.txt".into(),
                        origin: Origin::Listed(vcs::CommitId::new("aaaa".to_owned())),
                        untouched: true,
                    },
                    StackPath { path: "b.txt".into(), origin: Origin::Here, untouched: false },
                    StackPath { path: "c.txt".into(), origin: Origin::Unlisted, untouched: false },
                ],
            },
        ]
    }

    #[test]
    fn the_stack_prints_each_commit_then_its_paths_and_exits_one() {
        let (text, code) = stack_report(&listed(), false).expect("a report");
        assert_eq!(
            text,
            "kkkk c-kkkk merge\n  a.txt\nllll c-llll\n  a.txt (inherited)\n  b.txt\n  \
             c.txt (inherited)\n"
        );
        assert_eq!(code, ExitCode::Conflicts);
    }

    #[test]
    fn an_empty_stack_says_so_and_exits_zero() {
        assert_eq!(
            stack_report(&[], false).expect("a report"),
            (NO_CONFLICTED_COMMITS.to_owned(), ExitCode::Resolved)
        );
        assert_eq!(
            stack_report(&[], true).expect("a report"),
            ("[]\n".to_owned(), ExitCode::Resolved)
        );
    }

    #[test]
    fn the_stack_as_json_names_full_commits_and_inherited_paths() {
        let (text, _) = stack_report(&listed(), true).expect("a report");
        let value: serde_json::Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(value[1]["commit"], "bbbb");
        assert_eq!(value[1]["change_id"], "llll");
        assert_eq!(value[1]["summary"], serde_json::Value::Null);
        assert_eq!(
            value[0]["paths"][0],
            json!({"path": "a.txt", "inherited": false, "origin": null, "untouched": false})
        );
        assert_eq!(
            value[1]["paths"],
            json!([
                {"path": "a.txt", "inherited": true, "origin": "aaaa", "untouched": true},
                {"path": "b.txt", "inherited": false, "origin": null, "untouched": false},
                {"path": "c.txt", "inherited": true, "origin": null, "untouched": false},
            ])
        );
    }

    fn rewrite(resolved: bool, written: bool) -> Rewrite {
        Rewrite {
            target: change("kkkk", Some("merge")),
            resolved,
            sides: Some(if resolved { 1 } else { 2 }),
            rewritten: vec![CommitEffect {
                change: change("llll", None),
                before: vec!["a.txt".into(), "b.txt".into()],
                after: vec![],
            }],
            written,
            latest: None,
            stale: false,
            operation: String::new(),
        }
    }

    fn version(operation: &str, description: &str, state: VersionState) -> FileVersion {
        FileVersion {
            operation: operation.to_owned(),
            time: vcs::Timestamp { seconds: 1_794_560_400, offset_seconds: 3600 },
            description: description.to_owned(),
            commit: vcs::CommitId::new("cccc".to_owned()),
            state,
            previous: None,
        }
    }

    #[test]
    fn the_history_prints_each_version_with_its_short_operation_and_a_mark_off_a_file() {
        let versions = [
            version("0123456789abcdef", "snapshot working copy", VersionState::File),
            version("fedcba9876543210", "new empty commit", VersionState::Absent),
            version("00112233445566778899", "merge", VersionState::Conflict),
        ];
        assert_eq!(
            history_report(Utf8Path::new("a.txt"), &versions, false).expect("a report"),
            "01234567 2026-11-13T10:00:00+01:00 snapshot working copy\n\
             fedcba98 2026-11-13T10:00:00+01:00 new empty commit (absent)\n\
             00112233 2026-11-13T10:00:00+01:00 merge (conflict)\n"
        );
        let text = history_report(Utf8Path::new("a.txt"), &versions, true).expect("a report");
        let value: serde_json::Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(value["path"], "a.txt");
        assert_eq!(value["versions"][1]["operation"], "fedcba9876543210");
        assert_eq!(value["versions"][1]["state"], "absent");
        assert_eq!(value["versions"][2]["commit"], "cccc");
        assert_eq!(value["versions"][2]["time"], "2026-11-13T10:00:00+01:00");
    }

    #[test]
    fn a_time_jiff_cannot_place_prints_in_utc_or_as_seconds() {
        const BEYOND_ANY_ZONE: i32 = 27 * 3600;
        let time = |seconds, offset_seconds| rfc3339(vcs::Timestamp { seconds, offset_seconds });
        assert_eq!(time(0, -5400), "1969-12-31T22:30:00-01:30");
        assert_eq!(time(0, BEYOND_ANY_ZONE), "1970-01-01T00:00:00Z");
        assert_eq!(time(i64::MAX, 0), i64::MAX.to_string());
    }

    fn absorbed() -> Absorbed {
        let hunk = |number, goes| merge_session::jj_native::AbsorbHunk {
            number,
            path: "a.txt".into(),
            left: 2..3,
            right: 2..4,
            goes,
            before: b"c\n".to_vec(),
            after: b"C\nD\n".to_vec(),
        };
        Absorbed {
            operation: "0123456789abcdef0123".to_owned(),
            at: vcs::CommitId::new("c-at".to_owned()),
            hunks: vec![
                hunk(1, Goes::Into(change("kkkk", None))),
                hunk(2, Goes::Stays(Stay::NoCommit)),
                hunk(3, Goes::Into(change("kkkk", None))),
                hunk(4, Goes::Stays(Stay::WouldConflict(change("mmmm", None)))),
                hunk(5, Goes::Stays(Stay::Kept)),
            ],
            destinations: Vec::new(),
            skipped: vec![("b.bin".into(), "conflicted in the parents".to_owned())],
            rewrite: rewrite(true, true),
        }
    }

    #[test]
    fn absorb_lists_each_hunk_with_its_commit_then_the_skipped_paths() {
        assert_eq!(
            absorb_report(&absorbed(), false, false).expect("a report"),
            "at operation 01234567\n\
             1 a.txt left 2..3 right 2..4 -> kkkk c-kkkk\n\
             2 a.txt left 2..3 right 2..4 stays: no one commit in --into wrote its lines\n\
             3 a.txt left 2..3 right 2..4 -> kkkk c-kkkk\n\
             4 a.txt left 2..3 right 2..4 stays: would conflict in mmmm\n\
             5 a.txt left 2..3 right 2..4 stays: kept\n\
             skipped b.bin: conflicted in the parents\n"
        );
        let applied = absorb_report(&absorbed(), true, false).expect("a report");
        assert_eq!(
            applied.lines().skip(6).collect::<Vec<_>>(),
            ["absorbed 2 hunks into 1 commits", "  llll: a.txt, b.txt -> none"]
        );
        let value: serde_json::Value =
            serde_json::from_str(&absorb_report(&absorbed(), false, true).expect("a report"))
                .expect("JSON");
        assert_eq!(value["hunks"][0]["left"], json!([2, 3]));
        assert_eq!(value["hunks"][0]["target"]["commit"], "c-kkkk");
        assert_eq!(value["hunks"][1]["target"], serde_json::Value::Null);
        assert_eq!(value["hunks"][0]["stays"], serde_json::Value::Null);
        assert_eq!(value["hunks"][1]["stays"], json!({"reason": "no-commit", "commit": null}));
        assert_eq!(
            value["hunks"][3]["stays"],
            json!({"reason": "would-conflict", "commit": {"commit": "c-mmmm", "change_id": "mmmm"}})
        );
        assert_eq!(value["hunks"][4]["stays"], json!({"reason": "kept", "commit": null}));
        assert_eq!(value["skipped"][0]["path"], "b.bin");
        assert_eq!(value["written"], true);
        assert_eq!(value["operation"], "0123456789abcdef0123");
    }

    #[test]
    fn a_rewrite_names_the_commit_then_each_descendant_s_conflicts_before_and_after() {
        let path = Utf8Path::new("a.txt");
        assert_eq!(
            rewrite_report(path, &rewrite(true, true), false),
            "resolved a.txt in kkkk\n  llll: a.txt, b.txt -> none\n"
        );
        assert_eq!(
            rewrite_report(path, &rewrite(false, true), false).lines().next(),
            Some("saved with conflicts a.txt in kkkk")
        );
        assert_eq!(
            rewrite_report(path, &rewrite(true, false), true).lines().next(),
            Some("would resolve a.txt in kkkk")
        );
        assert_eq!(
            rewrite_report(path, &rewrite(false, false), false).lines().next(),
            Some("a.txt in kkkk is unchanged")
        );
    }

    #[test]
    fn a_rewrite_with_a_stale_working_copy_says_how_to_update_it() {
        let stale = Rewrite { stale: true, ..rewrite(true, true) };
        assert_eq!(
            rewrite_report(Utf8Path::new("a.txt"), &stale, false),
            "resolved a.txt in kkkk\n  llll: a.txt, b.txt -> none\n\
             the working copy is stale; run jj workspace update-stale\n"
        );
    }

    #[test]
    fn an_absorb_with_a_stale_working_copy_says_how_to_update_it() {
        let stale =
            Absorbed { rewrite: Rewrite { stale: true, ..rewrite(true, true) }, ..absorbed() };
        let applied = absorb_report(&stale, true, false).expect("a report");
        assert_eq!(
            applied.lines().skip(6).collect::<Vec<_>>(),
            [
                "absorbed 2 hunks into 1 commits",
                "  llll: a.txt, b.txt -> none",
                "the working copy is stale; run jj workspace update-stale"
            ]
        );
        let value: serde_json::Value =
            serde_json::from_str(&absorb_report(&stale, true, true).expect("a report"))
                .expect("JSON");
        assert_eq!(value["stale"], true);
        let fresh: serde_json::Value =
            serde_json::from_str(&absorb_report(&absorbed(), true, true).expect("a report"))
                .expect("JSON");
        assert_eq!(fresh["stale"], false);
    }

    #[test]
    fn evolog_report_marks_a_conflict_and_a_version_without_an_operation() {
        let evolog = Evolog {
            change_id: "kxyz".to_owned(),
            short_change_id: "kxyz".to_owned(),
            working_copy: true,
            versions: vec![
                ChangeVersion {
                    commit: vcs::CommitId::new("0123456789abcdef".to_owned()),
                    unique: 2,
                    operation: Some(VersionOperation {
                        id: "fedcba9876543210".to_owned(),
                        time: vcs::Timestamp { seconds: 1_795_338_000, offset_seconds: 3600 },
                        description: "rebase commit".to_owned(),
                    }),
                    conflicted: true,
                },
                ChangeVersion {
                    commit: vcs::CommitId::new("aaaabbbbccccdddd".to_owned()),
                    unique: 2,
                    operation: None,
                    conflicted: false,
                },
            ],
        };
        assert_eq!(
            evolog_report(&evolog, false).expect("a report"),
            "01234567 fedcba98 2026-11-22T10:00:00+01:00 rebase commit (conflict)\n\
             aaaabbbb - -\n"
        );
        let json: serde_json::Value =
            serde_json::from_str(&evolog_report(&evolog, true).expect("a report")).expect("JSON");
        assert_eq!(json["versions"][0]["conflicted"], true);
        assert_eq!(json["versions"][1]["operation"], serde_json::Value::Null);
        assert_eq!(json["versions"][1]["time"], serde_json::Value::Null);
    }
}
