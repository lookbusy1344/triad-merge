//! Reports of the jj-native commands (spec §7.5).

use std::fmt::Write as _;

use camino::Utf8Path;
use merge_session::jj_native::stays;
use merge_session::jj_native::{
    AbsorbHunk, Absorbed, ChangeKind, CommitEffect, Evolog, FileVersion, Goes, LineSide, LineTo,
    Origin, Rewrite, SHORT_ID, Split, SplitChange, SplitState, StackCommit, Stay, VersionState,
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

/// `absorb`'s report: a listing first names the operation it read; then one line per change,
/// its number, path, line ranges or kind, and the commit it goes into, `new K` or `stays`;
/// then each skipped path; with `apply`, the counts, each new commit and the rebased
/// descendants. Or as JSON.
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
                    "kind": h.kind.name(),
                    "left": h.left.as_ref().map(range),
                    "right": h.right.as_ref().map(range),
                    "target": h.target().map(|t| json!({"commit": t.commit, "change_id": t.change_id})),
                    "new": match h.goes { Goes::New(commit) => Some(commit), _ => None },
                    "stays": stays_json(&h.goes),
                    "lines": lines_json(&h.lines),
                    "fits": h.fits.as_ref().map(|fits| {
                        fits.iter()
                            .map(|c| json!({"commit": c.commit, "change_id": c.change_id}))
                            .collect::<Vec<_>>()
                    }),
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
            "commits": new_commits_json(&absorbed.commits),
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
            Goes::New(commit) => format!("-> new {commit}"),
            Goes::Stays(stay) => stays(stay),
        };
        let what = lines_or_kind(h.kind, h.left.as_ref(), h.right.as_ref());
        line(&mut text, format_args!("{} {} {what} {goes}", h.number, h.path));
        for choice in &h.lines {
            line(&mut text, format_args!("  lines {} -> new {}", line_span(choice), choice.commit));
        }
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
        if !absorbed.commits.is_empty() {
            let sent = absorbed
                .hunks
                .iter()
                .filter(|h| matches!(h.goes, Goes::New(_)) || !h.lines.is_empty())
                .count();
            let count = absorbed.commits.len();
            line(&mut text, format_args!("moved {sent} changes into {count} new commits"));
            new_commit_lines(&mut text, &absorbed.commits);
        }
        descendant_lines(&mut text, &absorbed.rewrite.rewritten);
        stale_line(&mut text, &absorbed.rewrite);
    }
    Ok(text)
}

/// `split`'s report (spec §7.5.6): a listing first names the state it read, a jj operation
/// or a git snapshot; then one line per change, its number, path, line ranges or kind, and
/// `-> K` or `stays`; then each skipped path; after a write, a count and each new commit. In
/// jj the last line names the commit split, as `@` or `source`. Or as JSON.
///
/// # Errors
///
/// [`serde_json::Error`] when the JSON cannot be written.
pub fn split_report(split: &Split, json: bool) -> Result<String, serde_json::Error> {
    let range = |r: &std::ops::Range<usize>| [r.start, r.end];
    let source = split.written_source.as_ref().unwrap_or(&split.source);
    if json {
        let changes: Vec<_> = split
            .changes
            .iter()
            .map(|c| {
                json!({
                    "change": c.number,
                    "path": c.path.as_str(),
                    "kind": c.kind.name(),
                    "left": c.left.as_ref().map(range),
                    "right": c.right.as_ref().map(range),
                    "to": c.to,
                    "lines": lines_json(&c.lines),
                })
            })
            .collect();
        let skipped: Vec<_> = split
            .skipped
            .iter()
            .map(|(path, reason)| json!({"path": path.as_str(), "reason": reason}))
            .collect();
        let repo = match split.repo {
            vcs::RepoKind::Jj => "jj",
            vcs::RepoKind::Git => "git",
        };
        let value = json!({
            "repo": repo,
            "operation": split.operation,
            "changes": changes,
            "skipped": skipped,
            "commits": new_commits_json(&split.commits),
            "source": {
                "commit": source.commit,
                "change_id": source.change_id,
                "working_copy": split.working_copy,
            },
            "written": split.state.is_written(),
            "stale": split.state == SplitState::Stale,
        });
        return Ok(format!("{}\n", serde_json::to_string_pretty(&value)?));
    }
    let mut text = String::new();
    if !split.state.is_written() {
        let short: String = split.operation.chars().take(SHORT_ID).collect();
        let state = match split.repo {
            vcs::RepoKind::Jj => "operation",
            vcs::RepoKind::Git => "snapshot",
        };
        line(&mut text, format_args!("at {state} {short}"));
    }
    for change in &split.changes {
        line(&mut text, format_args!("{}", change_line(change)));
        for choice in &change.lines {
            line(&mut text, format_args!("  lines {} -> {}", line_span(choice), choice.commit));
        }
    }
    for (path, reason) in &split.skipped {
        line(&mut text, format_args!("skipped {path}: {reason}"));
    }
    if split.state.is_written() {
        let moved = split.changes.iter().filter(|c| c.to.is_some() || !c.lines.is_empty()).count();
        line(&mut text, format_args!("split {moved} changes into {} commits", split.commits.len()));
        new_commit_lines(&mut text, &split.commits);
        // In git the files on disk stay as they were: no commit takes the place of the source.
        if split.repo == vcs::RepoKind::Jj {
            let name = if split.working_copy { SPLIT_WORKING_COPY } else { SPLIT_SOURCE };
            let (change, commit) = (source.id(IdKind::Change), source.id(IdKind::Commit));
            line(&mut text, format_args!("{name} {change} {commit}"));
        }
        if split.state == SplitState::Stale {
            line(&mut text, format_args!("{STALE_WORKING_COPY}"));
        }
    }
    Ok(text)
}

/// How `split`'s report names the commit it split: `@`, as jj names the working-copy commit,
/// or `source` for the commit `-r` names.
const SPLIT_WORKING_COPY: &str = "@";
const SPLIT_SOURCE: &str = "source";

/// One change of `split`'s listing, without its line end.
fn change_line(change: &SplitChange) -> String {
    let what = lines_or_kind(change.kind, change.left.as_ref(), change.right.as_ref());
    let to = change.to.map_or_else(|| "stays".to_owned(), |commit| format!("-> {commit}"));
    format!("{} {} {what} {to}", change.number, change.path)
}

/// Line choices as JSON: each side, its lines from 0, end excluded, and its commit.
fn lines_json(choices: &[LineTo]) -> Vec<serde_json::Value> {
    choices
        .iter()
        .map(|l| json!({"side": l.side.name(), "lines": [l.lines.start, l.lines.end], "to": l.commit}))
        .collect()
}

/// The lines of a line choice as `--to` takes them: `+A-B` or `-A` for one line, from 1.
fn line_span(choice: &LineTo) -> String {
    let sign = match choice.side {
        LineSide::Added => '+',
        LineSide::Removed => '-',
    };
    let (first, last) = (choice.lines.start + 1, choice.lines.end);
    if first == last { format!("{sign}{first}") } else { format!("{sign}{first}-{last}") }
}

/// A hunk's line ranges, `left A..B right C..D`, or the kind of a whole path.
fn lines_or_kind(
    kind: ChangeKind,
    left: Option<&std::ops::Range<usize>>,
    right: Option<&std::ops::Range<usize>>,
) -> String {
    match (kind, left, right) {
        (ChangeKind::Hunk, Some(left), Some(right)) => {
            format!("left {}..{} right {}..{}", left.start, left.end, right.start, right.end)
        }
        (kind, ..) => kind.name().to_owned(),
    }
}

/// One line for each new commit: its change ID, commit ID and description.
fn new_commit_lines(text: &mut String, commits: &[vcs::ChangeInfo]) {
    for commit in commits {
        let summary = commit.summary.as_deref().unwrap_or_default();
        match &commit.change_id {
            Some(change) => line(text, format_args!("{change} {} {summary}", commit.commit)),
            None => line(text, format_args!("{} {summary}", commit.commit)),
        }
    }
}

/// The new commits as `--json` gives them.
fn new_commits_json(commits: &[vcs::ChangeInfo]) -> Vec<serde_json::Value> {
    commits
        .iter()
        .map(|c| json!({"commit": c.commit, "change_id": c.change_id, "description": c.summary}))
        .collect()
}

/// Why a change stays, as `absorb --json` gives it; null for a change that moves.
fn stays_json(goes: &Goes) -> serde_json::Value {
    let commit = |c: &vcs::ChangeInfo| json!({"commit": c.commit, "change_id": c.change_id});
    match goes {
        Goes::Into(_) | Goes::New(_) => serde_json::Value::Null,
        Goes::Stays(Stay::NoCommit) => json!({"reason": "no-commit", "commit": null}),
        Goes::Stays(Stay::WouldConflict(c)) => {
            json!({"reason": "would-conflict", "commit": commit(c)})
        }
        Goes::Stays(Stay::Kept) => json!({"reason": "kept", "commit": null}),
        Goes::Stays(Stay::WholePath) => json!({"reason": "whole-path", "commit": null}),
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
            full: vcs::FullIds::default(),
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
            kind: ChangeKind::Hunk,
            left: Some(2..3),
            right: Some(2..4),
            goes,
            before: b"c\n".to_vec(),
            after: b"C\nD\n".to_vec(),
            lines: Vec::new(),
            fits: None,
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
            commits: Vec::new(),
            working_copy: true,
            parents: Vec::new(),
            has_children: false,
            rewrite: rewrite(true, true),
            relist: None,
        }
    }

    /// `absorbed` with hunk 2 and a new path sent into new commit 1, written.
    fn absorbed_with_a_new_commit() -> Absorbed {
        let mut absorbed = absorbed();
        absorbed.hunks[1].goes = Goes::New(1);
        absorbed.hunks.push(merge_session::jj_native::AbsorbHunk {
            number: 6,
            path: "new.txt".into(),
            kind: ChangeKind::Added,
            left: None,
            right: None,
            goes: Goes::New(1),
            before: Vec::new(),
            after: Vec::new(),
            lines: Vec::new(),
            fits: Some(Vec::new()),
        });
        absorbed.hunks.push(merge_session::jj_native::AbsorbHunk {
            number: 7,
            path: "run.sh".into(),
            kind: ChangeKind::Mode,
            left: None,
            right: None,
            goes: Goes::Stays(Stay::WholePath),
            before: Vec::new(),
            after: Vec::new(),
            lines: Vec::new(),
            fits: Some(vec![change("kkkk", None)]),
        });
        absorbed.commits = vec![change("nnnn", Some("first"))];
        absorbed
    }

    fn split() -> Split {
        let item = |number, path: &str, kind, lines: Option<[usize; 2]>, to| SplitChange {
            number,
            path: path.into(),
            kind,
            left: lines.map(|[start, end]| start..end),
            right: lines.map(|[start, end]| start..end + 1),
            before: Vec::new(),
            after: Vec::new(),
            to,
            lines: Vec::new(),
        };
        Split {
            repo: vcs::RepoKind::Jj,
            operation: "0123456789abcdef0123".to_owned(),
            source: change("mmmm", Some("work")),
            source_id: vcs::CommitId::new("c-mmmm".to_owned()),
            working_copy: true,
            parents: vec![change("pppp", Some("base"))],
            has_children: false,
            changes: vec![
                item(1, "a.txt", ChangeKind::Hunk, Some([1, 2]), Some(1)),
                item(2, "a.txt", ChangeKind::Hunk, Some([7, 8]), None),
                item(3, "new.txt", ChangeKind::Added, None, Some(2)),
                item(4, "run.sh", ChangeKind::Mode, None, None),
            ],
            skipped: vec![("c.txt".into(), "conflicted in the parents".to_owned())],
            commits: Vec::new(),
            written_source: None,
            relist: None,
            state: SplitState::Listed,
        }
    }

    #[test]
    fn split_lists_each_change_with_its_commit_then_the_skipped_paths() {
        assert_eq!(
            split_report(&split(), false).expect("a report"),
            "at operation 01234567\n\
             1 a.txt left 1..2 right 1..3 -> 1\n\
             2 a.txt left 7..8 right 7..9 stays\n\
             3 new.txt added -> 2\n\
             4 run.sh mode stays\n\
             skipped c.txt: conflicted in the parents\n"
        );
        let value: serde_json::Value =
            serde_json::from_str(&split_report(&split(), true).expect("a report")).expect("JSON");
        assert_eq!(
            value["changes"][0],
            json!({"change": 1, "path": "a.txt", "kind": "hunk", "left": [1, 2], "right": [1, 3], "to": 1, "lines": []})
        );
        assert_eq!(
            value["changes"][2],
            json!({"change": 3, "path": "new.txt", "kind": "added", "left": null, "right": null, "to": 2, "lines": []})
        );
        assert_eq!(value["changes"][3]["to"], serde_json::Value::Null);
        assert_eq!(
            value["skipped"][0],
            json!({"path": "c.txt", "reason": "conflicted in the parents"})
        );
        assert_eq!(value["commits"], json!([]));
        assert_eq!(
            value["source"],
            json!({"commit": "c-mmmm", "change_id": "mmmm", "working_copy": true})
        );
        assert_eq!(value["written"], false);
        assert_eq!(value["operation"], "0123456789abcdef0123");
    }

    #[test]
    fn a_written_split_names_each_new_commit_then_at() {
        let written = Split {
            commits: vec![change("kkkk", Some("first")), change("llll", Some("second"))],
            written_source: Some(change("mmmm", Some("work"))),
            state: SplitState::Written,
            ..split()
        };
        let text = split_report(&written, false).expect("a report");
        assert_eq!(
            text.lines().collect::<Vec<_>>(),
            [
                "1 a.txt left 1..2 right 1..3 -> 1",
                "2 a.txt left 7..8 right 7..9 stays",
                "3 new.txt added -> 2",
                "4 run.sh mode stays",
                "skipped c.txt: conflicted in the parents",
                "split 2 changes into 2 commits",
                "kkkk c-kkkk first",
                "llll c-llll second",
                "@ mmmm c-mmmm",
            ]
        );
        let value: serde_json::Value =
            serde_json::from_str(&split_report(&written, true).expect("a report")).expect("JSON");
        assert_eq!(
            value["commits"],
            json!([
                {"commit": "c-kkkk", "change_id": "kkkk", "description": "first"},
                {"commit": "c-llll", "change_id": "llll", "description": "second"},
            ])
        );
        assert_eq!(value["written"], true);
    }

    #[test]
    fn split_lists_the_line_choices_of_a_hunk_under_it_and_counts_the_hunk_as_moved() {
        let mut written = Split {
            commits: vec![change("kkkk", Some("first")), change("llll", Some("second"))],
            written_source: Some(change("mmmm", Some("work"))),
            state: SplitState::Written,
            ..split()
        };
        written.changes[1].lines = vec![
            LineTo { change: 2, side: LineSide::Added, lines: 7..9, commit: 2 },
            LineTo { change: 2, side: LineSide::Removed, lines: 7..8, commit: 1 },
        ];
        let text = split_report(&written, false).expect("a report");
        assert_eq!(
            text.lines().take(7).collect::<Vec<_>>(),
            [
                "1 a.txt left 1..2 right 1..3 -> 1",
                "2 a.txt left 7..8 right 7..9 stays",
                "  lines +8-9 -> 2",
                "  lines -8 -> 1",
                "3 new.txt added -> 2",
                "4 run.sh mode stays",
                "skipped c.txt: conflicted in the parents",
            ]
        );
        assert!(text.contains("\nsplit 3 changes into 2 commits\n"), "{text}");
        let value: serde_json::Value =
            serde_json::from_str(&split_report(&written, true).expect("a report")).expect("JSON");
        assert_eq!(
            value["changes"][1]["lines"],
            json!([
                {"side": "added", "lines": [7, 9], "to": 2},
                {"side": "removed", "lines": [7, 8], "to": 1},
            ])
        );
    }

    #[test]
    fn a_written_split_of_another_commit_names_it_as_the_source() {
        let written = Split {
            working_copy: false,
            commits: vec![change("kkkk", Some("first"))],
            written_source: Some(change("mmmm", Some("work"))),
            state: SplitState::Written,
            ..split()
        };
        let text = split_report(&written, false).expect("a report");
        assert_eq!(text.lines().last(), Some("source mmmm c-mmmm"));
        let value: serde_json::Value =
            serde_json::from_str(&split_report(&written, true).expect("a report")).expect("JSON");
        assert_eq!(
            value["source"],
            json!({"commit": "c-mmmm", "change_id": "mmmm", "working_copy": false})
        );
    }

    /// git has no change IDs and no working-copy commit: the report names the snapshot it
    /// listed at and each new commit by its commit ID alone.
    #[test]
    fn a_split_in_git_names_the_snapshot_and_the_new_commits_by_commit_id() {
        let git = |c: ChangeInfo| ChangeInfo { change_id: None, ..c };
        let listed = Split { repo: vcs::RepoKind::Git, ..split() };
        let text = split_report(&listed, false).expect("a report");
        assert_eq!(text.lines().next(), Some("at snapshot 01234567"));
        let written = Split {
            commits: vec![git(change("kkkk", Some("first"))), git(change("llll", Some("second")))],
            state: SplitState::Written,
            ..listed
        };
        let text = split_report(&written, false).expect("a report");
        assert_eq!(
            text.lines().skip(5).collect::<Vec<_>>(),
            ["split 2 changes into 2 commits", "c-kkkk first", "c-llll second"]
        );
        let value: serde_json::Value =
            serde_json::from_str(&split_report(&written, true).expect("a report")).expect("JSON");
        assert_eq!(value["repo"], "git");
        assert_eq!(
            value["commits"][0],
            json!({"commit": "c-kkkk", "change_id": null, "description": "first"})
        );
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
    fn absorb_names_a_new_commit_by_its_number_and_lists_the_new_commits_after_a_write() {
        let report = absorb_report(&absorbed_with_a_new_commit(), true, false).expect("a report");
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines[1], "2 a.txt left 2..3 right 2..4 -> new 1");
        assert_eq!(
            lines[5..8],
            [
                "6 new.txt added -> new 1",
                "7 run.sh mode stays: a whole path goes only where you send it",
                "skipped b.bin: conflicted in the parents",
            ]
        );
        assert_eq!(
            lines[8..],
            [
                "absorbed 2 hunks into 1 commits",
                "moved 2 changes into 1 new commits",
                "nnnn c-nnnn first",
                "  llll: a.txt, b.txt -> none",
            ]
        );
        let value: serde_json::Value = serde_json::from_str(
            &absorb_report(&absorbed_with_a_new_commit(), true, true).expect("a report"),
        )
        .expect("JSON");
        assert_eq!(value["hunks"][1]["new"], 1);
        assert_eq!(value["hunks"][1]["lines"], json!([]));
        assert_eq!(value["hunks"][1]["target"], serde_json::Value::Null);
        assert_eq!(value["hunks"][1]["stays"], serde_json::Value::Null);
        assert_eq!(value["hunks"][0]["new"], serde_json::Value::Null);
        assert_eq!(value["hunks"][0]["kind"], "hunk");
        assert_eq!(value["hunks"][5]["kind"], "added");
        assert_eq!(value["hunks"][5]["left"], serde_json::Value::Null);
        assert_eq!(value["hunks"][6]["stays"], json!({"reason": "whole-path", "commit": null}));
        assert_eq!(value["hunks"][6]["fits"], json!([{"commit": "c-kkkk", "change_id": "kkkk"}]));
        assert_eq!(value["hunks"][5]["fits"], json!([]));
        assert_eq!(value["hunks"][0]["fits"], serde_json::Value::Null);
        assert_eq!(
            value["commits"],
            json!([{"commit": "c-nnnn", "change_id": "nnnn", "description": "first"}])
        );
    }

    #[test]
    fn absorb_names_the_lines_of_a_kept_hunk_that_go_into_a_new_commit() {
        let mut absorbed = absorbed_with_a_new_commit();
        absorbed.hunks[0].goes = Goes::Stays(Stay::Kept);
        absorbed.hunks[0].lines =
            vec![LineTo { change: 1, side: LineSide::Added, lines: 2..3, commit: 1 }];
        let report = absorb_report(&absorbed, true, false).expect("a report");
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines[..2], ["1 a.txt left 2..3 right 2..4 stays: kept", "  lines +3 -> new 1"]);
        // Hunk 1 with its lines, hunk 2 and new.txt.
        assert_eq!(lines[10], "moved 3 changes into 1 new commits");
        let value: serde_json::Value =
            serde_json::from_str(&absorb_report(&absorbed, true, true).expect("a report"))
                .expect("JSON");
        assert_eq!(
            value["hunks"][0]["lines"],
            json!([{"side": "added", "lines": [2, 3], "to": 1}])
        );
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
