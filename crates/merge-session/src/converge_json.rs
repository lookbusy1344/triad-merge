//! The JSON of `converge` (spec §7.5.7): the objects that `--json` prints, and the line that
//! `--review --json` prints for a write in the window.

use serde_json::{Value, json};

use crate::converge_report::{rfc3339, value_name};
use crate::jj_native::{
    ConvergeAuthor, ConvergeOutcome, ConvergeValue, Converged, Divergences, DivergentChange,
    DivergentCopy, Outside, OutsideReason, Rewrite,
};

/// The object that `converge --json` prints.
#[must_use]
pub fn list_json(listed: &Divergences) -> Value {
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

/// The object that `converge --headless --json` prints.
#[must_use]
pub fn outcome_json(outcome: &ConvergeOutcome) -> Value {
    match outcome {
        ConvergeOutcome::NoDivergence(listed) => {
            nothing_json(&listed.operation, &Value::Null, &listed.skipped)
        }
        ConvergeOutcome::NeedsChoice { operation, change, needs } => {
            nothing_json(operation, &change_json(change, needs), &[])
        }
        ConvergeOutcome::Converged(done) => converged_json(done),
    }
}

/// The line that a write of `converge --review --json` prints, without its line end: the
/// object of `--headless --json`, with `event` and `command` in addition.
///
/// # Errors
///
/// [`serde_json::Error`] when the JSON cannot be written.
pub fn write_line(converged: &Converged) -> Result<String, serde_json::Error> {
    let mut object = converged_json(converged);
    if let Value::Object(fields) = &mut object {
        fields.insert("event".to_owned(), json!("write"));
        fields.insert("command".to_owned(), json!("converge"));
    }
    serde_json::to_string(&object)
}

fn converged_json(converged: &Converged) -> Value {
    let Converged { change, solution, rewrite, .. } = converged;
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
        "listing": change.listing,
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

fn author_json(author: &ConvergeAuthor) -> Value {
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
