//! `--headless --commands FILE`: apply a file of merge commands before writing the output
//! (spec §6.1). The file is JSON Lines, one [`Command`] per line, in the recovery journal's
//! encoding (`docs/json-schema.md`).

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::path::{Path, PathBuf};

use merge_content::digest::Digest;
use merge_core::document::{Command, CommandError, MergeDocument};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::SessionError;
use crate::edit_tree::Tree;

/// A command file line that does not parse or does not apply. Lines count from 1.
#[derive(Debug, thiserror::Error)]
pub enum ReplayError {
    #[error("line {line} is not a merge command: {source}")]
    Parse {
        line: usize,
        #[source]
        source: serde_json::Error,
    },
    #[error("line {line} does not apply: {source}")]
    Apply {
        line: usize,
        #[source]
        source: CommandError,
    },
    #[error("line {line} names a path without a change: {}", path.display())]
    Path { line: usize, path: PathBuf },
}

/// Apply the commands in the file at `path`, read under `limit`, to `document`, in order.
///
/// # Errors
///
/// [`SessionError::Read`] when the file cannot be read, [`SessionError::Commands`] for the first line
/// that does not parse or apply. The commands before it stay applied.
pub fn apply_file(
    document: &mut MergeDocument,
    path: &Path,
    limit: merge_content::ByteLimit,
) -> Result<(), SessionError> {
    let bytes = limit
        .read_file(path)
        .map_err(|source| SessionError::Read { path: path.to_owned(), source })?;
    apply(document, &bytes)
        .map_err(|source| SessionError::Commands { path: path.to_owned(), source })
}

/// Apply each line of `lines` as a [`Command`]. Lines of only whitespace are skipped.
///
/// # Errors
///
/// [`ReplayError`] for the first line that does not parse or apply.
pub fn apply(document: &mut MergeDocument, lines: &[u8]) -> Result<(), ReplayError> {
    parsed(lines).try_for_each(|parsed| {
        let (line, command) = parsed?;
        apply_line(document, command, line)
    })
}

/// The commands in the file at `path`, read under `limit`, once each applies in order to a
/// copy of `document`. The merge window then applies them, each one step of Undo (spec §6.1).
///
/// # Errors
///
/// [`SessionError::Read`] when the file cannot be read, [`SessionError::Commands`] for the
/// first line that does not parse or apply.
pub fn checked_file(
    document: &MergeDocument,
    path: &Path,
    limit: merge_content::ByteLimit,
) -> Result<Vec<Command>, SessionError> {
    let bytes = limit
        .read_file(path)
        .map_err(|source| SessionError::Read { path: path.to_owned(), source })?;
    checked(document, &bytes)
        .map_err(|source| SessionError::Commands { path: path.to_owned(), source })
}

/// Each line of `lines` as a [`Command`], once each applies in order to a copy of `document`.
///
/// # Errors
///
/// [`ReplayError`] for the first line that does not parse or apply.
pub fn checked(document: &MergeDocument, lines: &[u8]) -> Result<Vec<Command>, ReplayError> {
    // The copy takes the commands, so the window applies them to `document` as its own steps.
    let mut copy = document.clone();
    parsed::<Command>(lines)
        .map(|parsed| {
            let (line, command) = parsed?;
            apply_line(&mut copy, command.clone(), line)?;
            Ok(command)
        })
        .collect()
}

/// The token of `document` that `resolve --inspect` prints: a digest of its inputs, of the
/// line ranges of its regions and of its text. A command file numbers the regions of the
/// merge with this token only.
#[must_use]
pub fn listing(document: &MergeDocument) -> String {
    let mut digest = Digest::default();
    let inputs = document.inputs();
    for text in inputs.sides().iter().chain(inputs.bases()) {
        digest.field(&text.bytes());
    }
    for region in document.regions() {
        for range in region.bases.iter().chain(&region.sides) {
            digest.number(range.start).number(range.end);
        }
    }
    digest.field(document.text().as_bytes());
    digest.hex()
}

/// The command that lists the regions of a merge and gives its token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListedBy {
    /// `inspect BASE LEFT RIGHT`.
    Inspect,
    /// `resolve PATH --inspect`.
    Resolve,
}

impl ListedBy {
    /// How to get the token of the merge that refused another one.
    pub(crate) fn advice(self) -> &'static str {
        match self {
            Self::Inspect => "run inspect again with the -o, --title and merge flags of this merge",
            Self::Resolve => "run resolve --inspect again with the flags of this resolve",
        }
    }
}

/// Refuse `document` when its token is not `token`, which `listed_by` gives.
///
/// # Errors
///
/// [`SessionError::ListingChanged`] when [`listing`] of `document` differs from `token`.
pub fn check_listing(
    document: &MergeDocument,
    token: &str,
    listed_by: ListedBy,
) -> Result<(), SessionError> {
    if listing(document) == token {
        Ok(())
    } else {
        Err(SessionError::ListingChanged { token: token.to_owned(), listed_by })
    }
}

/// A line of a command file for [`Tree`]: the path below the trees, with `/` between its
/// names, and the command for that path.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PathCommand {
    path: PathBuf,
    command: Command,
}

/// A path of a [`Tree`] after the commands of a file that name it.
#[derive(Debug)]
pub struct PathReplay {
    pub document: MergeDocument,
    pub commands: Vec<Command>,
}

/// Apply the commands in the file at `path`, each line naming its path in `tree`, read under
/// `limit`. The paths' texts are read within `texts`. Gives each path that a command names,
/// by the index of its entry.
///
/// # Errors
///
/// As [`apply_file`], and for the first line that names a path without a change.
pub fn apply_tree_file(
    tree: &Tree,
    path: &Path,
    limit: merge_content::ByteLimit,
    texts: merge_content::ByteLimit,
) -> Result<BTreeMap<usize, PathReplay>, SessionError> {
    let fail = |source| SessionError::Commands { path: path.to_owned(), source };
    let bytes = limit
        .read_file(path)
        .map_err(|source| SessionError::Read { path: path.to_owned(), source })?;
    let mut paths = BTreeMap::new();
    for parsed in parsed::<PathCommand>(&bytes) {
        let (line, PathCommand { path, command }) = parsed.map_err(fail)?;
        let Some(ix) = tree.position(&path) else {
            return Err(fail(ReplayError::Path { line, path }));
        };
        let replayed = match paths.entry(ix) {
            Entry::Occupied(open) => open.into_mut(),
            Entry::Vacant(new) => {
                new.insert(PathReplay { document: tree.document(ix, texts)?, commands: Vec::new() })
            }
        };
        apply_line(&mut replayed.document, command.clone(), line).map_err(fail)?;
        replayed.commands.push(command);
    }
    Ok(paths)
}

/// Each line of `lines` that holds more than whitespace, parsed, with its number.
fn parsed<T: DeserializeOwned>(
    lines: &[u8],
) -> impl Iterator<Item = Result<(usize, T), ReplayError>> {
    lines
        .split(|&b| b == LINE_END)
        .zip(FIRST_LINE..)
        .filter(|(json, _)| !json.trim_ascii().is_empty())
        .map(|(json, line)| {
            serde_json::from_slice(json)
                .map(|parsed| (line, parsed))
                .map_err(|source| ReplayError::Parse { line, source })
        })
}

fn apply_line(
    document: &mut MergeDocument,
    command: Command,
    line: usize,
) -> Result<(), ReplayError> {
    document.apply(command).map(drop).map_err(|source| ReplayError::Apply { line, source })
}

const LINE_END: u8 = b'\n';
/// Error messages count lines from 1, as editors do.
const FIRST_LINE: usize = 1;

#[cfg(test)]
mod tests {
    use merge_core::document::Output;
    use merge_core::index::RegionIx;
    use merge_core::merge3::Source;
    use merge_core::testing::doc;

    use super::*;

    /// Regions: `a` unchanged, the L/R conflict, `c` unchanged.
    fn conflict() -> MergeDocument {
        doc("a\nb\nc\n", "a\nL\nc\n", "a\nR\nc\n")
    }

    fn applied(lines: &str) -> Output {
        let mut doc = conflict();
        apply(&mut doc, lines.as_bytes()).expect("the commands apply");
        doc.output()
    }

    #[test]
    fn the_token_of_a_merge_is_its_own() {
        let token = listing(&conflict());
        assert!(merge_content::digest::is_digest(&token), "{token}");
        check_listing(&conflict(), &token, ListedBy::Inspect).expect("the same merge");
    }

    #[test]
    fn a_merge_whose_regions_moved_has_another_token() {
        // A line above the conflict: region 1 starts one line lower.
        let moved = doc("0\na\nb\nc\n", "0\na\nL\nc\n", "0\na\nR\nc\n");
        let token = listing(&conflict());
        assert_eq!(
            check_listing(&moved, &token, ListedBy::Inspect)
                .expect_err("another merge")
                .to_string(),
            format!(
                "the merge differs from listing {token}; \
                 run inspect again with the -o, --title and merge flags of this merge"
            )
        );
    }

    #[test]
    fn a_merge_of_other_text_in_the_same_regions_has_another_token() {
        let other = doc("a\nb\nc\n", "a\nL\nc\n", "a\nX\nc\n");
        assert_ne!(listing(&other), listing(&conflict()));
    }

    #[test]
    fn other_merge_options_give_another_token() {
        use merge_core::document::MergeOptions;
        use merge_core::merge3::Refine;
        use merge_core::testing::doc_with;
        // Both sides add X first. Refinement splits X from the conflict into its own region.
        let (base, left, right) = ("a\nb\n", "X\nL\nb\n", "X\nR\nb\n");
        let refined = doc_with(base, left, right, MergeOptions::default());
        let whole = doc_with(
            base,
            left,
            right,
            MergeOptions { refine: Refine::Off, ..MergeOptions::default() },
        );
        assert_ne!(
            refined.regions().len(),
            whole.regions().len(),
            "the fixture gives other regions"
        );
        assert_ne!(listing(&refined), listing(&whole));
    }

    #[test]
    fn a_check_gives_the_commands_and_leaves_the_document_as_it_was() {
        let document = conflict();
        let lines = concat!(r#"{"Clear":{"region":1}}"#, "\n\n\"Undo\"\n");
        let commands = checked(&document, lines.as_bytes()).expect("the commands apply");
        assert_eq!(commands, [Command::Clear { region: RegionIx::new(1) }, Command::Undo]);
        assert_eq!(document.output(), conflict().output());
    }

    #[test]
    fn a_check_names_the_first_line_that_does_not_apply() {
        let lines = concat!(r#"{"Clear":{"region":1}}"#, "\n", r#"{"Clear":{"region":7}}"#);
        let error = checked(&conflict(), lines.as_bytes()).expect_err("region 7 is not there");
        assert!(matches!(error, ReplayError::Apply { line: 2, .. }), "{error}");
    }

    #[test]
    fn a_pick_resolves_the_conflict() {
        assert_eq!(
            applied(r#"{"Pick":{"region":1,"sources":[{"Side":1}]}}"#),
            Output::Resolved("a\nR\nc\n".to_owned())
        );
    }

    #[test]
    fn a_pick_keeps_the_order_given() {
        assert_eq!(
            applied(r#"{"Pick":{"region":1,"sources":[{"Side":1},{"Side":0}]}}"#),
            Output::Resolved("a\nR\nL\nc\n".to_owned())
        );
    }

    #[test]
    fn commands_apply_in_order_one_per_line() {
        let lines = concat!(
            r#"{"Toggle":{"region":1,"source":{"Base":0}}}"#,
            "\n",
            r#"{"Toggle":{"region":1,"source":{"Side":0}}}"#,
            "\n",
            "\"Undo\"\n",
        );
        assert_eq!(applied(lines), Output::Resolved("a\nb\nc\n".to_owned()));
    }

    #[test]
    fn undo_back_to_the_start_leaves_the_conflict() {
        let lines = concat!(r#"{"Clear":{"region":1}}"#, "\n\"Undo\"\n");
        assert_eq!(
            applied(lines),
            Output::Conflicted("a\n<<<<<<<\nL\n|||||||\nb\n=======\nR\n>>>>>>>\nc\n".to_owned())
        );
    }

    #[test]
    fn redo_repeats_the_undone_command() {
        let lines = concat!(r#"{"Clear":{"region":1}}"#, "\n\"Undo\"\n\"Redo\"\n");
        assert_eq!(applied(lines), Output::Resolved("a\nc\n".to_owned()));
    }

    #[test]
    fn an_edit_patches_the_result_text_by_byte() {
        let mut doc = doc("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n");
        let edit = r#"{"Edit":[{"range":{"start":2,"end":3},"text":"B"}]}"#;
        apply(&mut doc, edit.as_bytes()).expect("the edit applies");
        assert_eq!(doc.output(), Output::Resolved("A\nB\nC\n".to_owned()));
    }

    #[test]
    fn blank_lines_and_crlf_line_ends_are_accepted() {
        let lines = concat!("\r\n", r#"{"Pick":{"region":1,"sources":[{"Side":0}]}}"#, "\r\n  \n");
        assert_eq!(applied(lines), Output::Resolved("a\nL\nc\n".to_owned()));
    }

    #[test]
    fn no_commands_leave_the_automatic_merge() {
        assert_eq!(applied(""), conflict().output());
    }

    #[test]
    fn a_line_that_is_not_a_command_names_its_line() {
        let mut doc = conflict();
        let lines = concat!("\n", r#"{"Clear":{"region":1}}"#, "\n", r#"{"Take":1}"#, "\n");
        let error = apply(&mut doc, lines.as_bytes()).expect_err("Take is no command");
        assert!(matches!(error, ReplayError::Parse { line: 3, .. }), "{error:?}");
        assert!(error.to_string().starts_with("line 3 is not a merge command: "), "{error}");
    }

    #[test]
    fn invalid_utf8_on_a_line_is_a_parse_error() {
        let mut doc = conflict();
        let error = apply(&mut doc, b"\"Undo\xff\"\n").expect_err("not UTF-8");
        assert!(matches!(error, ReplayError::Parse { line: 1, .. }), "{error:?}");
    }

    #[test]
    fn a_command_that_does_not_apply_names_its_line_and_cause() {
        let mut doc = conflict();
        let lines = concat!("\"Undo\"\n", r#"{"Clear":{"region":3}}"#, "\n");
        let error = apply(&mut doc, lines.as_bytes()).expect_err("three regions");
        assert!(
            matches!(
                error,
                ReplayError::Apply {
                    line: 2,
                    source: CommandError::NoRegion { region, regions: 3 }
                } if region == RegionIx::new(3)
            ),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            "line 2 does not apply: no region 3: the merge has 3 regions"
        );
    }

    #[test]
    fn a_source_the_merge_lacks_does_not_apply() {
        let mut doc = conflict();
        let pick = r#"{"Pick":{"region":1,"sources":[{"Side":2}]}}"#;
        let error = apply(&mut doc, pick.as_bytes()).expect_err("two sides");
        assert!(
            matches!(
                error,
                ReplayError::Apply {
                    line: 1,
                    source: CommandError::NoInput { input: Source::Side(2) }
                }
            ),
            "{error:?}"
        );
    }

    #[test]
    fn processing_stops_at_the_first_bad_line() {
        let mut doc = conflict();
        let lines = concat!(
            r#"{"Clear":{"region":9}}"#,
            "\n",
            r#"{"Pick":{"region":1,"sources":[{"Side":0}]}}"#,
            "\n"
        );
        apply(&mut doc, lines.as_bytes()).expect_err("region 9");
        assert_eq!(doc.output(), conflict().output());
    }
}
