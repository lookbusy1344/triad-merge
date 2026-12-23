//! The text that `converge` prints (spec §7.5.7), on the command line and at the end of its
//! window.

use std::fmt::Write as _;

use vcs::{ChangeInfo, IdKind};

use crate::jj_native::{
    CommitEffect, ConvergeAuthor, ConvergeValue, Converged, ConvergedAll, ConvergedChange,
    Divergences, DivergentChange, DivergentCopy, Outside, OutsideReason, Solution,
};

/// What `converge` prints when no change is listed.
pub const NO_DIVERGENT_CHANGES: &str = "no divergent changes";

/// What a stale working copy after a written rewrite needs.
pub const STALE_WORKING_COPY: &str = "the working copy is stale; run jj workspace update-stale";

/// Append `args` and a newline to `text`.
pub fn line(text: &mut String, args: std::fmt::Arguments<'_>) {
    // Writing to a `String` cannot fail.
    let _ = writeln!(text, "{args}");
}

/// Append one line for each descendant: its change and its conflicted paths before and after.
pub fn descendant_lines(text: &mut String, descendants: &[CommitEffect]) {
    for d in descendants {
        let change = d.change.id(IdKind::Change);
        line(text, format_args!("  {change}: {} -> {}", list(&d.before), list(&d.after)));
    }
}

/// `paths` joined by commas, or `none`.
fn list(paths: &[camino::Utf8PathBuf]) -> String {
    if paths.is_empty() {
        NONE.to_owned()
    } else {
        paths
            .iter()
            .map(camino::Utf8PathBuf::as_path)
            .map(camino::Utf8Path::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// An empty value in a report.
const NONE: &str = "none";

/// `time` in its own offset, RFC 3339; in UTC when the offset is out of jiff's range, and
/// seconds since the epoch when the time is.
#[must_use]
pub fn rfc3339(time: vcs::Timestamp) -> String {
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

/// The report of `--list`: each change with its copies, the values that need a choice and the
/// copies outside the revset, then the changes that are not listed.
#[must_use]
pub fn listed(listed: &Divergences) -> String {
    if listed.changes.is_empty() {
        return none_listed(listed);
    }
    let mut text = String::new();
    for change in &listed.changes {
        line(&mut text, format_args!("{} {} copies", change_of(change), change.copies.len()));
        for copy in &change.copies {
            line(&mut text, format_args!("  {}", copy_line(copy)));
        }
        let needs = change.needs();
        if !needs.is_empty() {
            let names: Vec<_> = needs.iter().copied().map(value_name).collect();
            line(&mut text, format_args!("  needs a choice: {}", names.join(", ")));
        }
        outside_lines(&mut text, change);
    }
    skipped_lines(&mut text, &listed.skipped);
    text
}

/// The report when `listed` holds no change: the changes that are not listed, each with the
/// reason.
#[must_use]
pub fn none_listed(listed: &Divergences) -> String {
    let mut text = format!("{NO_DIVERGENT_CHANGES}\n");
    skipped_lines(&mut text, &listed.skipped);
    text
}

/// The report of a converge, or on a dry run of what it would do: one line for the change, its
/// conflicted paths, the rebased descendants and the copies that stay.
#[must_use]
pub fn converged(converged: &Converged, dry_run: bool) -> String {
    let Converged { change, solution, rewrite, .. } = converged;
    let verb = if dry_run { "would converge" } else { "converged" };
    let mut text = String::new();
    solution_lines(&mut text, verb, change, solution);
    descendant_lines(&mut text, &rewrite.rewritten);
    outside_lines(&mut text, change);
    if rewrite.stale {
        line(&mut text, format_args!("{STALE_WORKING_COPY}"));
    }
    text
}

/// The report of a converge of several changes: the lines of each change, then the rebased
/// descendants of them all.
#[must_use]
pub fn converged_all(converged: &ConvergedAll) -> String {
    let ConvergedAll { changes, rewrite } = converged;
    let mut text = String::new();
    for ConvergedChange { change, solution, .. } in changes {
        solution_lines(&mut text, "converged", change, solution);
        outside_lines(&mut text, change);
    }
    descendant_lines(&mut text, &rewrite.rewritten);
    if rewrite.stale {
        line(&mut text, format_args!("{STALE_WORKING_COPY}"));
    }
    text
}

/// One line for `change`, then its conflicted paths.
fn solution_lines(text: &mut String, verb: &str, change: &DivergentChange, solution: &Solution) {
    let (copies, commit) = (change.copies.len(), solution.change.id(IdKind::Commit));
    line(text, format_args!("{verb} {copies} copies of {} into {commit}", change_of(change)));
    for path in &solution.conflicts {
        line(text, format_args!("  conflict in {path}"));
    }
}

/// The refusal of a converge of `change` while `needs` have no choice: each value with its
/// flag, then the value of each copy. It ends without a line end.
#[must_use]
pub fn needs_choice(change: &DivergentChange, needs: &[ConvergeValue]) -> String {
    let flags: Vec<_> =
        needs.iter().map(|&need| format!("{} ({})", value_name(need), flags(need))).collect();
    let mut text = format!("{} needs a choice: {}\n", change_of(change), flags.join(", "));
    for &need in needs {
        for copy in &change.copies {
            let commit = copy.change.id(IdKind::Commit);
            let value = value_of(copy, need);
            line(&mut text, format_args!("  {commit} {}: {value}", value_name(need)));
        }
    }
    text.truncate(text.trim_end().len());
    text
}

/// The name of `value` in a report and in JSON.
#[must_use]
pub fn value_name(value: ConvergeValue) -> &'static str {
    match value {
        ConvergeValue::Parents => "parents",
        ConvergeValue::Description => "description",
        ConvergeValue::Author => "author",
    }
}

fn flags(value: ConvergeValue) -> &'static str {
    match value {
        ConvergeValue::Parents => "--parents-of",
        ConvergeValue::Description => "--description-of or -m",
        ConvergeValue::Author => "--author-of",
    }
}

fn value_of(copy: &DivergentCopy, value: ConvergeValue) -> String {
    match value {
        ConvergeValue::Parents => {
            copy.parents.iter().map(commit_line).collect::<Vec<_>>().join(", ")
        }
        ConvergeValue::Description => indented(&copy.description),
        ConvergeValue::Author => author(&copy.author),
    }
}

/// `text` with each line after the first under it, or `none`.
fn indented(text: &str) -> String {
    const INDENT: &str = "\n    ";
    let text = text.trim_end();
    if text.is_empty() {
        return NONE.to_owned();
    }
    text.lines().enumerate().fold(String::with_capacity(text.len()), |mut out, (ix, line)| {
        match (ix, line.is_empty()) {
            (0, _) => {}
            (_, true) => out.push('\n'),
            (_, false) => out.push_str(INDENT),
        }
        out.push_str(line);
        out
    })
}

fn author(author: &ConvergeAuthor) -> String {
    format!("{} <{}> {}", author.name, author.email, rfc3339(author.time))
}

/// The short ID of `change`.
fn change_of(change: &DivergentChange) -> &str {
    change.copies.first().map_or(&change.change_id, |copy| copy.change.id(IdKind::Change))
}

/// The commit ID of `commit` and its summary.
fn commit_line(commit: &ChangeInfo) -> String {
    [Some(commit.id(IdKind::Commit)), commit.summary.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

fn copy_line(copy: &DivergentCopy) -> String {
    [Some(copy.change.id(IdKind::Commit)), copy.working_copy.then_some("@")]
        .into_iter()
        .flatten()
        .chain(copy.bookmarks.iter().map(String::as_str))
        .chain(copy.change.summary.as_deref())
        .chain((!copy.conflicts.is_empty()).then_some("(conflict)"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Why `outside` stays as it is, after its commit ID.
#[must_use]
pub fn outside_reason(reason: OutsideReason) -> &'static str {
    match reason {
        OutsideReason::Immutable => "is immutable",
        OutsideReason::Revset => "is not in the revset",
    }
}

fn outside_lines(text: &mut String, change: &DivergentChange) {
    for one in &change.outside {
        let commit = one.commit.id(IdKind::Commit);
        line(text, format_args!("  {commit} {}", outside_reason(one.reason)));
    }
}

fn skipped_lines(text: &mut String, skipped: &[Outside]) {
    for one in skipped {
        let (change, commit) = (one.commit.id(IdKind::Change), one.commit.id(IdKind::Commit));
        line(text, format_args!("skipped {change}: {commit} {}", outside_reason(one.reason)));
    }
}
