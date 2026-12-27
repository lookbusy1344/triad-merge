//! The model of `split` that both backends share: the changes of a source against its
//! parents, the choices that send them into new commits, and the text of a file with a part
//! of its changes (spec §7.5.6, `DESIGN.md` §I8).

use std::ops::Range;

use camino::Utf8PathBuf;
use merge_content::ByteLimit;

/// git's binary rule: a NUL byte within this many leading bytes makes a file binary.
pub const BINARY_SNIFF_BYTES: usize = 8000;

/// What one change of the source is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    /// A hunk of a file that holds text on both sides.
    Hunk,
    Added,
    Deleted,
    /// A change of the executable bit.
    Mode,
    /// A change with a symbolic link or a submodule on one side.
    Other,
}

impl ChangeKind {
    /// The name the listing and `--json` give.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Hunk => "hunk",
            Self::Added => "added",
            Self::Deleted => "deleted",
            Self::Mode => "mode",
            Self::Other => "other",
        }
    }
}

/// The side of a hunk a line is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineSide {
    /// A line of the parents' file that the hunk removes.
    Removed,
    /// A line of the source's file that the hunk adds.
    Added,
}

impl LineSide {
    /// The name the listing, `--json` and the errors give.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Removed => "removed",
            Self::Added => "added",
        }
    }

    /// The index of the side in a pair: 0 for removed lines, 1 for added lines.
    fn index(self) -> usize {
        usize::from(self == Self::Added)
    }
}

/// Lines of one hunk that go into a commit, in place of the hunk's own choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineTo {
    /// The hunk, from 1.
    pub change: usize,
    pub side: LineSide,
    /// The lines, from 0, end excluded: in the parents' file for [`LineSide::Removed`], in the
    /// source's file for [`LineSide::Added`].
    pub lines: Range<usize>,
    /// The commit, from 1.
    pub commit: usize,
}

/// Where the new commits go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Placement {
    /// A chain on the parents of the source, with the source on the last commit.
    #[default]
    UnderWorkingCopy,
    /// Each commit on the parents of the source, beside it.
    Parallel,
}

/// What a `split` call lists and writes.
#[derive(Debug, Clone, Copy)]
pub struct SplitRequest<'a> {
    /// The revset of the one commit to split; the working copy without one.
    pub rev: Option<&'a str>,
    /// The paths to list; all without any.
    pub paths: &'a [Utf8PathBuf],
    /// The description of each new commit, commit 1 first.
    pub commits: &'a [String],
    /// Each `(change, commit)`: change N goes into commit K, both from 1.
    pub to: &'a [(usize, usize)],
    /// Lines of hunks that go into a commit other than their hunk's. A later choice of a line
    /// replaces an earlier one.
    pub lines: &'a [LineTo],
    pub placement: Placement,
    pub apply: bool,
    /// The state a listing read; the write refuses when the repository moved past it.
    pub listed_at: Option<&'a str>,
}

/// One change of the source against its parents, as the listing names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitChange {
    /// From 1, in path order then line order.
    pub number: usize,
    pub path: Utf8PathBuf,
    pub kind: ChangeKind,
    /// For a hunk: the lines it replaces in the parents' file, from 0, end excluded.
    pub left: Option<Range<usize>>,
    /// For a hunk: the lines it holds in the source's file.
    pub right: Option<Range<usize>>,
    /// For a hunk: its lines as the parents' file holds them. Empty for a whole path.
    pub before: Vec<u8>,
    /// For a hunk: its lines as the source's file holds them.
    pub after: Vec<u8>,
    /// The commit it goes into, from 1; none when it stays in the source.
    pub to: Option<usize>,
    /// For a hunk: the line choices of the request that name it, in request order.
    pub lines: Vec<LineTo>,
}

/// What `split` found, and on `--apply` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Split {
    /// The repository the changes are in.
    pub repo: crate::RepoKind,
    /// The state the changes were read at, which a write names to refuse a repository that
    /// moved past it: in jj the full ID of the operation after the snapshot, in git the ID
    /// of a commit of the files on disk on `HEAD`.
    pub operation: String,
    /// The token that `--listed-at` takes. In jj, the first characters of the operation ID
    /// and a digest of the source and of its changes in order. In git, the ID of the commit
    /// of the files.
    pub listing: String,
    /// The commit split, as the listing read it.
    pub source: crate::ChangeInfo,
    pub source_id: crate::CommitId,
    /// The source is the working-copy commit in jj, the files on disk in git.
    pub working_copy: bool,
    /// Set while two or more visible commits have the change ID of the source. None in git.
    pub divergence: Option<crate::Divergence>,
    /// The parents of the source, first parent first.
    pub parents: Vec<crate::ChangeInfo>,
    /// The source has children, so `--parallel` refuses.
    pub has_children: bool,
    pub changes: Vec<SplitChange>,
    /// Paths it cannot divide, with the reason.
    pub skipped: Vec<(Utf8PathBuf, String)>,
    /// The new commits, commit 1 first; empty before a write.
    pub commits: Vec<crate::ChangeInfo>,
    /// The full description of each new commit, in the order of [`Split::commits`].
    pub messages: Vec<String>,
    /// The source after a write; none before it.
    pub written_source: Option<crate::ChangeInfo>,
    /// The revset that names the source in a later call, after this call: its change ID, or
    /// its full commit ID while the change is divergent. None in git, and when the write
    /// abandoned the source.
    pub relist: Option<String>,
    pub state: SplitState,
}

/// What a `split` call did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitState {
    /// It listed the changes and wrote nothing.
    Listed,
    Written,
    /// It wrote the commits, but the working copy could not be updated to them.
    Stale,
}

impl SplitState {
    /// The state of a write that is `written`, and `stale` when the working copy could not
    /// be updated.
    #[must_use]
    pub fn of(written: bool, stale: bool) -> Self {
        match (written, stale) {
            (false, _) => Self::Listed,
            (true, false) => Self::Written,
            (true, true) => Self::Stale,
        }
    }

    #[must_use]
    pub fn is_written(self) -> bool {
        self != Self::Listed
    }
}

/// A choice that names nothing, or a write that cannot hold the choices.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SplitError {
    /// A choice of a change that does not exist.
    #[error("no change {change}; there are {count}")]
    NoChange { change: usize, count: usize },
    /// A choice of a new commit that no `-m` names.
    #[error("no commit {commit}; there are {count}")]
    NoCommit { commit: usize, count: usize },
    /// A line choice of a change that is not a hunk.
    #[error("change {0} is not a hunk; only a hunk has lines")]
    NotAHunk(usize),
    /// A line choice of a line outside the hunk, by its line number from 1.
    #[error("change {change} holds no {side} line {line}")]
    NoLine { change: usize, side: &'static str, line: usize },
    /// A line choice with no line in its range.
    #[error("change {change}: the range of {side} lines is empty")]
    NoLines { change: usize, side: &'static str },
    /// A write with a new commit that no change goes into.
    #[error("commit {0} takes no change")]
    EmptyCommit(usize),
    /// A write that would change a path it does not move: a file and the directory that
    /// replaces it cannot part.
    #[error("{0} would change too: move a file and the directory that replaces it together")]
    DraggedPath(Utf8PathBuf),
}

/// The byte ranges of a hunk: in the parents' file, then in the source's file.
pub type RangePair = (Range<usize>, Range<usize>);

/// The commit of each line of a hunk, removed lines then added lines: none for a line that
/// stays in the source.
pub type LineTargets = [Vec<Option<usize>>; 2];

/// One change of a source, by the index of its path in the backend's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub path: usize,
    pub kind: ChangeKind,
    /// For a hunk: its byte ranges in the parents' file and the source's.
    pub ranges: Option<RangePair>,
    /// For a hunk: its line ranges, from 0, in the same files.
    pub lines: Option<[Range<usize>; 2]>,
    pub to: Option<usize>,
    /// For a hunk with line choices: the commit of each line.
    pub line_to: Option<LineTargets>,
}

impl Item {
    /// A whole change of path `path`: a change that has no lines.
    #[must_use]
    pub fn whole(path: usize, kind: ChangeKind) -> Self {
        Self { path, kind, ranges: None, lines: None, to: None, line_to: None }
    }

    /// The hunks of path `path`, with their byte ranges `hunks` in `left` and `right`, in
    /// text order.
    pub fn hunks(
        path: usize,
        [left, right]: [&[u8]; 2],
        hunks: impl IntoIterator<Item = RangePair>,
    ) -> impl Iterator<Item = Self> {
        let mut counters = [LineCounter::new(left), LineCounter::new(right)];
        hunks.into_iter().map(move |ranges| {
            let lines = [counters[0].lines(&ranges.0), counters[1].lines(&ranges.1)];
            Self { ranges: Some(ranges), lines: Some(lines), ..Self::whole(path, ChangeKind::Hunk) }
        })
    }

    /// Each commit a part of the change goes into, none for a part that stays.
    pub fn targets(&self) -> impl Iterator<Item = Option<usize>> + '_ {
        let lines = self.line_to.iter().flatten().flatten().copied();
        std::iter::once(self.to).filter(|_| self.line_to.is_none()).chain(lines)
    }

    /// Whether `holds` takes every part of the change, none, or some.
    pub fn held(&self, holds: &dyn Fn(Option<usize>) -> bool) -> Held {
        let (mut any, mut all) = (false, true);
        for target in self.targets() {
            let taken = holds(target);
            any |= taken;
            all &= taken;
        }
        match (any, all) {
            (_, true) => Held::All,
            (false, _) => Held::None,
            _ => Held::Some,
        }
    }
}

/// How much of a change a tree holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    None,
    Some,
    All,
}

/// Apply `request.to` and `request.lines` to `items`, refusing a choice that names nothing,
/// and, for a write, a commit that takes no change.
///
/// # Errors
///
/// [`SplitError::NoChange`], [`SplitError::NoCommit`], the errors of [`assign_lines`], and
/// [`SplitError::EmptyCommit`] for a write.
pub fn choose(items: &mut [Item], request: &SplitRequest<'_>) -> Result<(), SplitError> {
    let (changes, commits) = (items.len(), request.commits.len());
    for &(change, commit) in request.to {
        let item = change
            .checked_sub(1)
            .and_then(|index| items.get_mut(index))
            .ok_or(SplitError::NoChange { change, count: changes })?;
        if !(1..=commits).contains(&commit) {
            return Err(SplitError::NoCommit { commit, count: commits });
        }
        item.to = Some(commit);
    }
    for choice in request.lines {
        let change = choice.change;
        let item = change
            .checked_sub(1)
            .and_then(|index| items.get_mut(index))
            .ok_or(SplitError::NoChange { change, count: changes })?;
        assign_lines(choice, item.lines.as_ref(), item.to, &mut item.line_to, commits)?;
    }
    if request.apply
        && let Some(empty) =
            (1..=commits).find(|k| !items.iter().any(|item| item.targets().any(|t| t == Some(*k))))
    {
        return Err(SplitError::EmptyCommit(empty));
    }
    Ok(())
}

/// Check `choice` against the line ranges of its change, `hunk` (none for a change that is
/// not a hunk), and the `commits` new commits. Then send its lines into its commit in
/// `line_to`, which starts with each line of the hunk at `to`.
///
/// # Errors
///
/// [`SplitError::NotAHunk`], [`SplitError::NoLines`], [`SplitError::NoLine`] and
/// [`SplitError::NoCommit`].
pub fn assign_lines(
    choice: &LineTo,
    hunk: Option<&[Range<usize>; 2]>,
    to: Option<usize>,
    line_to: &mut Option<LineTargets>,
    commits: usize,
) -> Result<(), SplitError> {
    let (change, side) = (choice.change, choice.side.name());
    let hunk = hunk.ok_or(SplitError::NotAHunk(change))?;
    let index = choice.side.index();
    let held = &hunk[index];
    if choice.lines.is_empty() {
        return Err(SplitError::NoLines { change, side });
    }
    if let Some(line) =
        [choice.lines.start, choice.lines.end - 1].into_iter().find(|line| !held.contains(line))
    {
        return Err(SplitError::NoLine { change, side, line: line + 1 });
    }
    if !(1..=commits).contains(&choice.commit) {
        return Err(SplitError::NoCommit { commit: choice.commit, count: commits });
    }
    let sides = line_to.get_or_insert_with(|| hunk.clone().map(|lines| vec![to; lines.len()]));
    let start = choice.lines.start - held.start;
    sides[index][start..start + choice.lines.len()].fill(Some(choice.commit));
    Ok(())
}

/// Each item as the listing names it, numbered from 1. `path` gives the path of an item's
/// path index and, for a file that holds text on both sides, its text in the parents and in
/// the source.
pub fn describe<'a>(
    items: &[Item],
    request: &SplitRequest<'_>,
    path: &dyn Fn(usize) -> (Utf8PathBuf, Option<[&'a [u8]; 2]>),
) -> Vec<SplitChange> {
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let (shown, text) = path(item.path);
            let hunk = item.ranges.as_ref().zip(text);
            let (left, right) = item.lines.clone().map(|[left, right]| (left, right)).unzip();
            SplitChange {
                number: index + 1,
                path: shown,
                kind: item.kind,
                left,
                right,
                before: hunk
                    .map_or_else(Vec::new, |((left, _), [text, _])| text[left.clone()].to_vec()),
                after: hunk
                    .map_or_else(Vec::new, |((_, right), [_, text])| text[right.clone()].to_vec()),
                to: item.to,
                lines: request.lines.iter().filter(|l| l.change == index + 1).cloned().collect(),
            }
        })
        .collect()
}

/// The parents' text `left` with the parts of its hunks `hunks` that `holds` takes, where
/// `right` is the source's text. In a hunk, that is the removed lines it does not take, then
/// the added lines it takes (`DESIGN.md` §H6).
#[must_use]
pub fn text_with(
    [left, right]: [&[u8]; 2],
    hunks: &[&Item],
    holds: &dyn Fn(Option<usize>) -> bool,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(right.len());
    let mut at = 0;
    for item in hunks {
        let Some((from, to)) = &item.ranges else { continue };
        out.extend_from_slice(&left[at..from.start]);
        at = from.end;
        let target = |side: usize, line: usize| {
            item.line_to.as_ref().map_or(item.to, |sides| sides[side][line])
        };
        push_hunk(&mut out, [&left[from.clone()], &right[to.clone()]], &|side, line| {
            holds(target(side, line))
        });
    }
    out.extend_from_slice(&left[at..]);
    out
}

/// Add to `out` the text of one hunk, `[removed, added]`, with the lines that `taken` accepts
/// by side (0 removed, 1 added) and line from 0: the removed lines it does not take, then the
/// added lines it takes (`DESIGN.md` §H6). A last line without a newline gets one when a
/// line follows it.
pub fn push_hunk(
    out: &mut Vec<u8>,
    [removed, added]: [&[u8]; 2],
    taken: &dyn Fn(usize, usize) -> bool,
) {
    let kept = lines_of(removed).enumerate().filter(|(line, _)| !taken(0, *line));
    let added = lines_of(added).enumerate().filter(|(line, _)| taken(1, *line));
    for (_, line) in kept.chain(added) {
        if out.last().is_some_and(|&byte| byte != b'\n') {
            out.push(b'\n');
        }
        out.extend_from_slice(line);
    }
}

/// The lines of `bytes`, each with its newline.
fn lines_of(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes.split_inclusive(|&byte| byte == b'\n')
}

/// Why split and absorb skip a path with a binary file on either side: a binary file has no
/// lines to route.
pub const BINARY_REASON: &str = "binary file";

/// Whether `bytes` hold a NUL byte within [`BINARY_SNIFF_BYTES`], as git tells binary files.
#[must_use]
pub fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(BINARY_SNIFF_BYTES).any(|&byte| byte == 0)
}

/// Why split and absorb skip a changed file with too many lines on either side
/// ([`has_too_many_lines`]).
pub const TOO_MANY_LINES_REASON: &str = "too many lines";

/// Whether `bytes` hold more lines than `limit` lets a text hold ([`ByteLimit::max_lines`]).
/// A line diff holds data for each line, so its cost follows the lines and not the bytes.
#[must_use]
pub fn has_too_many_lines(bytes: &[u8], limit: ByteLimit) -> bool {
    let max_lines = limit.max_lines();
    // Each line takes a byte or more, so most files need no count.
    bytes.len() > max_lines && lines_of(bytes).count() > max_lines
}

/// Gives the lines of byte ranges of one text that come in text order, in one pass over it.
pub struct LineCounter<'a> {
    text: &'a [u8],
    /// The bytes counted, and the newlines in them.
    at: usize,
    newlines: usize,
}

impl<'a> LineCounter<'a> {
    #[must_use]
    pub fn new(text: &'a [u8]) -> Self {
        Self { text, at: 0, newlines: 0 }
    }

    /// The line range, from 0, of the byte range `bytes`, which starts and ends at line
    /// starts or at the end of the text. A last line without a newline counts as a line.
    /// `bytes` does not start before the end of the range before it.
    pub fn lines(&mut self, bytes: &Range<usize>) -> Range<usize> {
        self.line(bytes.start)..self.line(bytes.end)
    }

    #[expect(clippy::naive_bytecount, reason = "one pass over each file; not worth a dependency")]
    fn line(&mut self, end: usize) -> usize {
        self.newlines += self.text[self.at..end].iter().filter(|&&byte| byte == b'\n').count();
        self.at = end;
        let unterminated =
            end == self.text.len() && self.text.last().is_some_and(|&byte| byte != b'\n');
        self.newlines + usize::from(unterminated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_past_the_line_limit_has_too_many_lines_and_one_at_it_has_not() {
        // 256 MiB / 32 bytes for each line.
        const MAX_LINES: usize = 8_388_608;
        let past = |bytes: &[u8]| has_too_many_lines(bytes, ByteLimit::DEFAULT);
        let mut text = vec![b'\n'; MAX_LINES];
        assert!(!past(&text));
        text.push(b'a');
        assert!(past(&text), "text after the last newline is a line");
        text[0] = b'a';
        assert!(!past(&text), "bytes are no lines");
    }

    #[test]
    fn a_nul_byte_after_the_sniff_length_is_text() {
        let mut late = vec![b'a'; BINARY_SNIFF_BYTES];
        late.push(0);
        assert!(!is_binary(&late));
        late[BINARY_SNIFF_BYTES - 1] = 0;
        assert!(is_binary(&late));
        assert!(!is_binary(b""));
    }

    #[test]
    fn one_counter_gives_the_lines_of_ranges_in_text_order() {
        let mut counter = LineCounter::new(b"a\nb\nc\nd");
        assert_eq!(counter.lines(&(0..2)), 0..1);
        assert_eq!(counter.lines(&(2..2)), 1..1);
        assert_eq!(counter.lines(&(4..7)), 2..4);
        assert_eq!(counter.lines(&(7..7)), 4..4);
    }

    #[test]
    fn lines_count_newlines_before_each_end() {
        assert_eq!(LineCounter::new(b"a\nb\nc\n").lines(&(2..4)), 1..2);
        assert_eq!(LineCounter::new(b"a\nb\nc\n").lines(&(6..6)), 3..3);
    }

    #[test]
    fn lines_count_a_last_line_without_a_newline() {
        assert_eq!(LineCounter::new(b"a\nb\nc").lines(&(4..5)), 2..3);
        assert_eq!(LineCounter::new(b"a\nb\nc").lines(&(0..5)), 0..3);
        assert_eq!(LineCounter::new(b"a\nb\nc").lines(&(5..5)), 3..3);
        assert_eq!(LineCounter::new(b"c").lines(&(0..1)), 0..1);
        assert_eq!(LineCounter::new(b"").lines(&(0..0)), 0..0);
    }
}
