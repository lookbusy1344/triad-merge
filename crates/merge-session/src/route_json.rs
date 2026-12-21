//! The JSON of `split` and `absorb` (spec §7.5.3, §7.5.6): the object that `--json` prints,
//! and the lines that `--review --json` prints for each write and each Undo in the window.

use serde_json::{Value, json};

use crate::jj_native::{
    Absorbed, CommitEffect, Goes, LineTo, Placement, Split, SplitState, Stay, Undoable,
};

/// The object that `split --json` prints.
#[must_use]
pub fn split_json(split: &Split) -> Value {
    let range = |r: &std::ops::Range<usize>| [r.start, r.end];
    let source = split.written_source.as_ref().unwrap_or(&split.source);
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
    let repo = match split.repo {
        vcs::RepoKind::Jj => "jj",
        vcs::RepoKind::Git => "git",
    };
    json!({
        "repo": repo,
        "operation": split.operation,
        "listing": split.listing,
        "changes": changes,
        "skipped": skipped_json(&split.skipped),
        "commits": new_commits_json(&split.commits, &split.messages),
        "source": {
            "commit": source.commit,
            "change_id": source.change_id,
            "working_copy": split.working_copy,
        },
        "written": split.state.is_written(),
        "stale": split.state == SplitState::Stale,
    })
}

/// The object that `absorb --json` prints.
#[must_use]
pub fn absorb_json(absorbed: &Absorbed) -> Value {
    let range = |r: &std::ops::Range<usize>| [r.start, r.end];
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
    json!({
        "operation": absorbed.operation,
        "listing": absorbed.listing,
        "hunks": hunks,
        "skipped": skipped_json(&absorbed.skipped),
        "commits": new_commits_json(&absorbed.commits, &absorbed.messages),
        "rewritten": rewritten_json(&absorbed.rewrite.rewritten),
        "written": absorbed.rewrite.written,
        "stale": absorbed.rewrite.stale,
    })
}

/// What `--review --json` prints for an event of the window: one JSON object on one line.
pub enum ReviewEvent<'a> {
    /// Save or Done wrote the choices, with the new commits placed as `placement` says.
    SplitWrite {
        split: &'a Split,
        placement: Placement,
    },
    AbsorbWrite {
        absorbed: &'a Absorbed,
        placement: Placement,
    },
    /// Undo reverted the write of the operation `operation`.
    Undo {
        write: Undoable,
        operation: &'a str,
        stale: bool,
    },
}

/// The line of `event`, without its line end: the object of `--json` for a write, with
/// `event`, `command` and `placement` in addition, or an object for an Undo.
///
/// # Errors
///
/// [`serde_json::Error`] when the JSON cannot be written.
pub fn review_line(event: &ReviewEvent<'_>) -> Result<String, serde_json::Error> {
    let with = |mut object: Value, command: &str, placement: Placement| {
        if let Value::Object(fields) = &mut object {
            fields.insert("event".to_owned(), json!("write"));
            fields.insert("command".to_owned(), json!(command));
            fields.insert("placement".to_owned(), json!(placement_name(placement)));
        }
        object
    };
    let value = match event {
        ReviewEvent::SplitWrite { split, placement } => {
            with(split_json(split), "split", *placement)
        }
        ReviewEvent::AbsorbWrite { absorbed, placement } => {
            with(absorb_json(absorbed), "absorb", *placement)
        }
        ReviewEvent::Undo { write, operation, stale } => json!({
            "event": "undo",
            "command": command_name(*write),
            "operation": operation,
            "stale": stale,
        }),
    };
    serde_json::to_string(&value)
}

/// The command whose write `write` undoes.
fn command_name(write: Undoable) -> &'static str {
    match write {
        Undoable::Absorb => "absorb",
        Undoable::Split => "split",
    }
}

/// Line choices as JSON: each side, its lines from 0, end excluded, and its commit.
fn lines_json(choices: &[LineTo]) -> Vec<Value> {
    choices
        .iter()
        .map(|l| json!({"side": l.side.name(), "lines": [l.lines.start, l.lines.end], "to": l.commit}))
        .collect()
}

fn skipped_json(skipped: &[(camino::Utf8PathBuf, String)]) -> Vec<Value> {
    skipped.iter().map(|(path, reason)| json!({"path": path.as_str(), "reason": reason})).collect()
}

/// The name of `placement` in a line of `--review --json`.
fn placement_name(placement: Placement) -> &'static str {
    match placement {
        Placement::UnderWorkingCopy => "chain",
        Placement::Parallel => "parallel",
    }
}

/// The new commits as `--json` gives them: `description` is the first line of `message`.
fn new_commits_json(commits: &[vcs::ChangeInfo], messages: &[String]) -> Vec<Value> {
    commits
        .iter()
        .enumerate()
        .map(|(ix, c)| {
            json!({
                "commit": c.commit,
                "change_id": c.change_id,
                "description": c.summary,
                "message": messages.get(ix),
            })
        })
        .collect()
}

/// `paths` as strings.
fn path_names(paths: Vec<&camino::Utf8Path>) -> Vec<&str> {
    paths.into_iter().map(camino::Utf8Path::as_str).collect()
}

/// Each commit that the write rewrote, with the paths in conflict that it added and removed.
fn rewritten_json(effects: &[CommitEffect]) -> Vec<Value> {
    effects
        .iter()
        .map(|effect| {
            json!({
                "commit": effect.change.commit,
                "change_id": effect.change.change_id,
                "conflicts_added": path_names(effect.gained()),
                "conflicts_removed": path_names(effect.gone()),
            })
        })
        .collect()
}

/// Why a change stays, as `absorb --json` gives it; null for a change that moves.
fn stays_json(goes: &Goes) -> Value {
    let commit = |c: &vcs::ChangeInfo| json!({"commit": c.commit, "change_id": c.change_id});
    match goes {
        Goes::Into(_) | Goes::New(_) => Value::Null,
        Goes::Stays(Stay::NoCommit) => json!({"reason": "no-commit", "commit": null}),
        Goes::Stays(Stay::WouldConflict(c)) => {
            json!({"reason": "would-conflict", "commit": commit(c)})
        }
        Goes::Stays(Stay::Kept) => json!({"reason": "kept", "commit": null}),
        Goes::Stays(Stay::WholePath) => json!({"reason": "whole-path", "commit": null}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_undo_is_one_line_that_names_the_command_and_the_operation() {
        let line = review_line(&ReviewEvent::Undo {
            write: Undoable::Split,
            operation: "0123abcd",
            stale: true,
        })
        .expect("JSON");
        assert!(!line.contains('\n'), "{line}");
        assert_eq!(
            serde_json::from_str::<Value>(&line).expect("JSON"),
            json!({"event": "undo", "command": "split", "operation": "0123abcd", "stale": true})
        );
    }
}
