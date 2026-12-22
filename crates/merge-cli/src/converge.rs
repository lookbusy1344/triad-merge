//! `converge` without a window (spec §7.5.7): its report as text or JSON, and its exit codes.

use std::path::Path;

use merge_session::converge_json::{list_json, outcome_json};
use merge_session::converge_report;
use merge_session::invocation::ConvergeChoices;
use merge_session::jj_native::{
    ConvergeMode, ConvergeOutcome, ConvergeRequest, DescriptionChoice, converge, described,
    divergences,
};
use merge_session::repository::Discovery;
use serde_json::Value;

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
        files: &[],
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
