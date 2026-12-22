//! `converge` without a window (spec §7.5.7): its JSON, and its exit codes.

use std::path::Path;

use merge_session::converge_report::{self, rfc3339, value_name};
use merge_session::jj_native::{
    ConvergeMode, ConvergeOutcome, ConvergeRequest, ConvergeValue, Converged, DescriptionChoice,
    Divergences, DivergentChange, DivergentCopy, Outside, OutsideReason, Rewrite, converge,
    described, divergences,
};
use merge_session::repository::Discovery;
use serde_json::{Value, json};

use crate::args::ConvergeChoices;
use crate::{CliError, ExitCode};

/// `converge --list` or `--json`: the divergent changes, 0 when none is listed, else 1.
///
/// # Errors
///
/// [`CliError`] outside a jj repository or for a revset that jj cannot resolve.
pub fn list(
    cwd: &Path,
    revsets: &[String],
    json: bool,
    discovery: &Discovery,
) -> Result<(String, ExitCode), CliError> {
    let listed = divergences(cwd, revsets, discovery)?;
    let code = if listed.changes.is_empty() { ExitCode::Resolved } else { ExitCode::Conflicts };
    let text = if json { pretty(&list_json(&listed))? } else { converge_report::listed(&listed) };
    Ok((text, code))
}

/// `converge --headless`: the solution of the one change in `revsets`, written, or on a dry
/// run only reported. 0 when the solution holds no conflict, 1 when it does, and 3 with
/// `json` when a value needs a choice.
///
/// # Errors
///
/// [`CliError::NeedsChoice`] without `json` when a value needs a choice, and [`CliError`]
/// when the repository refuses the converge.
pub fn headless(
    cwd: &Path,
    revsets: &[String],
    choices: &ConvergeChoices,
    dry_run: bool,
    json: bool,
    discovery: &Discovery,
) -> Result<(String, ExitCode), CliError> {
    let message = choices.message.as_deref().map(described);
    let request = ConvergeRequest {
        revsets,
        change: None,
        parents_of: choices.parents_of.as_deref(),
        description: message
            .as_deref()
            .map(DescriptionChoice::Text)
            .or(choices.description_of.as_deref().map(DescriptionChoice::Of)),
        author_of: choices.author_of.as_deref(),
        replaced: &[],
        mode: if dry_run { ConvergeMode::DryRun } else { ConvergeMode::Write },
    };
    let outcome = converge(cwd, &request, discovery)?;
    let code = match &outcome {
        ConvergeOutcome::NoDivergence(_) => ExitCode::Resolved,
        ConvergeOutcome::NeedsChoice { .. } => ExitCode::Error,
        ConvergeOutcome::Converged(done) if done.solution.conflicts.is_empty() => {
            ExitCode::Resolved
        }
        ConvergeOutcome::Converged(_) => ExitCode::Conflicts,
    };
    if json {
        return Ok((pretty(&outcome_json(&outcome))?, code));
    }
    match &outcome {
        ConvergeOutcome::NoDivergence(listed) => Ok((converge_report::none_listed(listed), code)),
        ConvergeOutcome::NeedsChoice { change, needs, .. } => {
            Err(CliError::NeedsChoice(converge_report::needs_choice(change, needs)))
        }
        ConvergeOutcome::Converged(done) => Ok((converge_report::converged(done, dry_run), code)),
    }
}

fn pretty(value: &Value) -> Result<String, serde_json::Error> {
    Ok(format!("{}\n", serde_json::to_string_pretty(value)?))
}

fn list_json(listed: &Divergences) -> Value {
    json!({
        "operation": listed.operation,
        "changes": listed
            .changes
            .iter()
            .map(|change| change_json(change, &change.needs()))
            .collect::<Vec<_>>(),
        "skipped": skipped_json(&listed.skipped),
    })
}

fn skipped_json(skipped: &[Outside]) -> Vec<Value> {
    skipped
        .iter()
        .map(|one| {
            json!({
                "change_id": one.change_id,
                "commit": one.commit.full.commit,
                "reason": reason_name(one),
            })
        })
        .collect()
}

fn outcome_json(outcome: &ConvergeOutcome) -> Value {
    match outcome {
        ConvergeOutcome::NoDivergence(listed) => {
            nothing_json(&listed.operation, &Value::Null, &listed.skipped)
        }
        ConvergeOutcome::NeedsChoice { operation, change, needs } => {
            nothing_json(operation, &change_json(change, needs), &[])
        }
        ConvergeOutcome::Converged(done) => {
            let Converged { change, solution, rewrite, .. } = done.as_ref();
            json!({
                "operation": rewrite.operation,
                "change": change_json(change, &[]),
                "solution": {
                    "commit": solution.id.as_str(),
                    "description": solution.description,
                    "parents": commits(&solution.parents),
                    "author": author_json(&solution.author),
                    "conflicts": paths(&solution.conflicts),
                },
                "rewritten": rewritten_json(rewrite),
                "written": rewrite.written,
                "stale": rewrite.stale,
                "skipped": [],
            })
        }
    }
}

/// The object of a converge that has no solution.
fn nothing_json(operation: &str, change: &Value, skipped: &[Outside]) -> Value {
    json!({
        "operation": operation,
        "change": change,
        "solution": null,
        "rewritten": [],
        "written": false,
        "stale": false,
        "skipped": skipped_json(skipped),
    })
}

fn change_json(change: &DivergentChange, needs: &[ConvergeValue]) -> Value {
    json!({
        "change_id": change.change_id,
        "copies": change.copies.iter().map(copy_json).collect::<Vec<_>>(),
        "outside": change.outside.iter().map(|one| json!({
            "commit": one.commit.full.commit,
            "reason": reason_name(one),
        })).collect::<Vec<_>>(),
        "needs": needs.iter().copied().map(value_name).collect::<Vec<_>>(),
    })
}

fn copy_json(copy: &DivergentCopy) -> Value {
    json!({
        "commit": copy.id.as_str(),
        "working_copy": copy.working_copy,
        "bookmarks": copy.bookmarks,
        "description": copy.description,
        "parents": commits(&copy.parents),
        "author": author_json(&copy.author),
        "conflicts": paths(&copy.conflicts),
        "parents_allowed": copy.parents_allowed,
    })
}

fn author_json(author: &merge_session::jj_native::ConvergeAuthor) -> Value {
    json!({"name": author.name, "email": author.email, "timestamp": rfc3339(author.time)})
}

fn rewritten_json(rewrite: &Rewrite) -> Vec<Value> {
    rewrite
        .rewritten
        .iter()
        .map(|effect| {
            json!({
                "commit": effect.change.full.commit,
                "change_id": effect.change.full.change,
                "conflicts_added": paths(&effect.gained()),
                "conflicts_removed": paths(&effect.gone()),
            })
        })
        .collect()
}

fn paths(paths: &[impl AsRef<camino::Utf8Path>]) -> Vec<&str> {
    paths.iter().map(|path| path.as_ref().as_str()).collect()
}

fn commits(commits: &[vcs::ChangeInfo]) -> Vec<&str> {
    commits.iter().map(|commit| commit.full.commit.as_str()).collect()
}

fn reason_name(outside: &Outside) -> &'static str {
    match outside.reason {
        OutsideReason::Immutable => "immutable",
        OutsideReason::Revset => "revset",
    }
}
