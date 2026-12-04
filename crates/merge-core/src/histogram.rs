//! git's histogram line diff with git's slider compaction, for the merge (spec §4.2) and,
//! with git's indent heuristic, the two-way diff (spec §4.6).
//!
//! The merge must place hunks as git `merge-file` does, or conflicts form in other places.
//! imara-diff's histogram strips the common prefix and suffix first and picks anchors in
//! another order, so its hunks differ from git's on repetitive input. This module follows
//! the histogram design from `JGit`, which git's `xhistogram.c` also follows: no prefix or suffix
//! stripping; scan `after` in order, skip past each matched run, and keep a new run only when
//! it is longer or its rarest line is rarer than the best so far.
//!
//! git's scan costs each region its whole length. Where every split takes one run off the
//! front of a region, the cost grows with the square of the file. Two shortcuts keep git's
//! anchors and drop that cost: the larger part of each split narrows the occurrence table in
//! place, and a scan stops once no run left in it could replace the best (`RunBound`).

use std::cmp::Ordering;
use std::ops::{Add, Range};

use imara_diff::{Algorithm, Diff, Token};

use crate::diff::{Hunk, widen_one};

/// A line that occurs more often than this in a region of `before` is too common to anchor on.
/// When every line the two regions share is that common, the region falls back to Myers.
const MAX_CHAIN_LENGTH: usize = 64;

/// Where compaction leaves a group of changed lines that can slide and meets no change in
/// the other file.
#[derive(Clone, Copy)]
pub(crate) enum Placement<'a> {
    /// As low as it goes, as git `merge-file` places it.
    Lowest,
    /// Where git's indent heuristic scores it best, as git `diff` places it, from the
    /// [`indent`] of each line of `before` and `after`.
    Indent { before: &'a [Option<u8>], after: &'a [Option<u8>] },
}

/// The hunks that turn `before` into `after`, as git's histogram diff places them.
pub(crate) fn diff(
    before: &[Token],
    after: &[Token],
    num_tokens: u32,
    placement: Placement<'_>,
) -> Vec<Hunk> {
    let mut removed = vec![false; before.len()];
    let mut added = vec![false; after.len()];
    let bound = RunBound::new(before, after, num_tokens);
    let mut table = Occurrences::new(num_tokens, before.len());
    // Each region marks only its own lines, so the order regions run in changes nothing.
    // A region from this stack fills the table afresh; the larger part of each split then
    // runs next on the same table, narrowed by the lines the split drops.
    let mut pending = vec![(0..before.len(), 0..after.len())];
    while let Some(first) = pending.pop() {
        table.fill(before, &first.0);
        let mut next = Some(first);
        while let Some((a, b)) = next.take() {
            if a.is_empty() || b.is_empty() {
                removed[a].fill(true);
                added[b].fill(true);
                continue;
            }
            match anchor(&table, &bound, before, after, &a, &b) {
                Anchor::Run { a: run_a, b: run_b } => {
                    let head = (a.start..run_a.start, b.start..run_b.start);
                    let tail = (run_a.end..a.end, run_b.end..b.end);
                    let (larger, smaller) =
                        if head.0.len() > tail.0.len() { (head, tail) } else { (tail, head) };
                    table.narrow(before, &larger.0);
                    pending.push(smaller);
                    next = Some(larger);
                }
                Anchor::None => {
                    removed[a].fill(true);
                    added[b].fill(true);
                }
                Anchor::TooCommon => {
                    myers(
                        (&mut removed[a.clone()], &before[a]),
                        (&mut added[b.clone()], &after[b]),
                        num_tokens,
                    );
                }
            }
        }
    }
    let (before_indents, after_indents) = match placement {
        Placement::Lowest => (None, None),
        Placement::Indent { before, after } => (Some(before), Some(after)),
    };
    compact((&mut removed, before), (&mut added, after), before_indents, num_tokens);
    compact((&mut added, after), (&mut removed, before), after_indents, num_tokens);
    hunks(&removed, &added)
}

enum Anchor {
    /// A run of equal lines to split the regions around.
    Run { a: Range<usize>, b: Range<usize> },
    /// The regions share no line.
    None,
    /// Every shared line occurs more than [`MAX_CHAIN_LENGTH`] times in `before`'s region.
    TooCommon,
}

/// Each line's positions in one region of `before`, in order: a counting sort into one flat
/// array. The arrays indexed by token are allocated once per diff; filling the table for a
/// region and clearing it again touch only that region's lines.
struct Occurrences {
    /// Occurrences of each token in the region.
    count: Vec<u32>,
    /// Where each token's positions start in `positions`.
    offset: Vec<u32>,
    positions: Vec<usize>,
    /// The tokens filled since the last clear; a narrowed token may have a count of zero.
    tokens: Vec<Token>,
    /// The lines of `before` the table holds.
    region: Range<usize>,
}

impl Occurrences {
    fn new(num_tokens: u32, lines: usize) -> Self {
        let tokens = widen_one(num_tokens);
        Self {
            count: vec![0; tokens],
            offset: vec![0; tokens],
            positions: Vec::with_capacity(lines),
            tokens: Vec::new(),
            region: 0..0,
        }
    }

    fn fill(&mut self, lines: &[Token], region: &Range<usize>) {
        for t in self.tokens.drain(..) {
            self.count[index(t)] = 0;
        }
        for &t in &lines[region.clone()] {
            let count = &mut self.count[index(t)];
            if *count == 0 {
                self.tokens.push(t);
            }
            *count += 1;
        }
        let mut next = 0;
        for &t in &self.tokens {
            self.offset[index(t)] = next;
            next += self.count[index(t)];
        }
        self.positions.clear();
        self.positions.resize(region.len(), 0);
        // Fill each token's slots in order, using `offset` as a cursor, then wind it back.
        for i in region.clone() {
            let at = &mut self.offset[index(lines[i])];
            self.positions[index_u32(*at)] = i;
            *at += 1;
        }
        for &t in &self.tokens {
            self.offset[index(t)] -= self.count[index(t)];
        }
        self.region = region.clone();
    }

    /// Hold only `to`, a part of the current region, at the cost of the lines dropped. Each
    /// token's positions are in order, so the lines dropped from the front are the first of
    /// their token's positions, and those dropped from the back the last.
    fn narrow(&mut self, lines: &[Token], to: &Range<usize>) {
        for &t in &lines[self.region.start..to.start] {
            self.count[index(t)] -= 1;
            self.offset[index(t)] += 1;
        }
        for &t in &lines[to.end..self.region.end] {
            self.count[index(t)] -= 1;
        }
        self.region = to.clone();
    }

    /// The positions of `token` in the region, in order; empty if it does not occur.
    fn of(&self, token: Token) -> &[usize] {
        let (start, count) = (self.offset[index(token)], self.count[index(token)]);
        if count == 0 {
            return &[];
        }
        &self.positions[index_u32(start)..index_u32(start + count)]
    }
}

fn index(token: Token) -> usize {
    index_u32(token.0)
}

fn index_u32(n: u32) -> usize {
    widen_one(n)
}

/// The longest run of equal lines that can end on each line of `after`: one more than the
/// number of adjacent pairs of lines up to it that also stand side by side somewhere in
/// `before`. A run in any region is a run of the whole files, so this bounds them all.
struct RunBound {
    /// A max tree over the bounds: node `n` has children `2n` and `2n + 1`, and leaf `i`
    /// sits at `leaves + i`.
    tree: Vec<usize>,
    leaves: usize,
}

impl RunBound {
    fn new(before: &[Token], after: &[Token], num_tokens: u32) -> Self {
        let pairs = Pairs::new(before, num_tokens);
        let leaves = after.len().next_power_of_two();
        let mut tree = vec![0; 2 * leaves];
        let mut run = 0;
        for (i, (&line, previous)) in
            after.iter().zip(std::iter::once(None).chain(after.iter().map(Some))).enumerate()
        {
            run = match previous {
                Some(&previous) if pairs.contains(previous, line) => run + 1,
                _ => 1,
            };
            tree[leaves + i] = run;
        }
        for node in (1..leaves).rev() {
            tree[node] = tree[2 * node].max(tree[2 * node + 1]);
        }
        Self { tree, leaves }
    }

    /// The last line of `after` in `range` on which a run longer than `len` could end.
    fn last_longer(&self, range: &Range<usize>, len: usize) -> Option<usize> {
        self.descend(1, 0..self.leaves, range, len)
    }

    fn descend(
        &self,
        node: usize,
        span: Range<usize>,
        range: &Range<usize>,
        len: usize,
    ) -> Option<usize> {
        if span.end <= range.start || range.end <= span.start || self.tree[node] <= len {
            return None;
        }
        if span.len() == 1 {
            return Some(span.start);
        }
        let middle = span.start + span.len() / 2;
        self.descend(2 * node + 1, middle..span.end, range, len)
            .or_else(|| self.descend(2 * node, span.start..middle, range, len))
    }
}

/// The pairs of adjacent lines in `before`: for each token, the sorted tokens that follow it.
struct Pairs {
    /// Where each token's followers start in `followers`; one more entry than tokens.
    start: Vec<usize>,
    followers: Vec<Token>,
}

impl Pairs {
    fn new(lines: &[Token], num_tokens: u32) -> Self {
        // A counting sort: `start` counts each token's followers, then holds where each
        // token's slots start, then serves as the fill cursor and ends one token on.
        let mut start = vec![0; widen_one(num_tokens) + 1];
        for pair in lines.windows(2) {
            start[index(pair[0])] += 1;
        }
        let mut sum = 0;
        for slot in &mut start {
            (*slot, sum) = (sum, sum + *slot);
        }
        let mut followers = vec![Token(0); lines.len().saturating_sub(1)];
        for pair in lines.windows(2) {
            let at = &mut start[index(pair[0])];
            followers[*at] = pair[1];
            *at += 1;
        }
        start.rotate_right(1);
        start[0] = 0;
        for t in 0..start.len() - 1 {
            followers[start[t]..start[t + 1]].sort_unstable_by_key(|f| f.0);
        }
        Self { start, followers }
    }

    fn contains(&self, first: Token, second: Token) -> bool {
        let t = index(first);
        self.followers[self.start[t]..self.start[t + 1]]
            .binary_search_by_key(&second.0, |f| f.0)
            .is_ok()
    }
}

fn anchor(
    table: &Occurrences,
    bound: &RunBound,
    before: &[Token],
    after: &[Token],
    a: &Range<usize>,
    b: &Range<usize>,
) -> Anchor {
    let count = |i: usize| table.of(before[i]).len();

    let mut best: Option<(Range<usize>, Range<usize>)> = None;
    // git starts from an empty run that counts as length 1 and a limit one past the cap.
    let mut best_len = 1;
    let mut best_count = MAX_CHAIN_LENGTH + 1;
    let mut shared = false;
    // Once the best run holds a line unique in the region, only a longer run replaces it:
    // the scan ends past the last line where one could end. Held with the length it is for.
    let mut last_longer: Option<(usize, Option<usize>)> = None;
    let mut b_at = b.start;
    while b_at < b.end {
        if best_count == 1 {
            let end = match last_longer {
                Some((len, end)) if len == best_len => end,
                _ => {
                    let end = bound.last_longer(&(b_at..b.end), best_len);
                    last_longer = Some((best_len, end));
                    end
                }
            };
            if end.is_none_or(|end| end < b_at) {
                break;
            }
        }
        let mut b_next = b_at + 1;
        let positions = table.of(after[b_at]);
        if !positions.is_empty() {
            shared = true;
            if positions.len() <= best_count {
                let mut k = 0;
                while let Some(&start) = positions.get(k) {
                    let mut rarest = positions.len();
                    let note = |rarest: &mut usize, i: usize| {
                        if *rarest > 1 {
                            *rarest = (*rarest).min(count(i));
                        }
                    };
                    let (mut a_start, mut b_start) = (start, b_at);
                    while a_start > a.start
                        && b_start > b.start
                        && before[a_start - 1] == after[b_start - 1]
                    {
                        a_start -= 1;
                        b_start -= 1;
                        note(&mut rarest, a_start);
                    }
                    let (mut a_end, mut b_end) = (start + 1, b_at + 1);
                    while a_end < a.end && b_end < b.end && before[a_end] == after[b_end] {
                        note(&mut rarest, a_end);
                        a_end += 1;
                        b_end += 1;
                    }
                    b_next = b_next.max(b_end);
                    if best_len < a_end - a_start || rarest < best_count {
                        best = Some((a_start..a_end, b_start..b_end));
                        best_len = a_end - a_start;
                        best_count = rarest;
                    }
                    // Resume at the first occurrence past this run.
                    k += positions[k..].iter().take_while(|&&p| p < a_end).count();
                }
            }
        }
        b_at = b_next;
    }
    match best {
        _ if shared && best_count > MAX_CHAIN_LENGTH => Anchor::TooCommon,
        Some((a, b)) => Anchor::Run { a, b },
        None => Anchor::None,
    }
}

/// A run of changed lines, possibly empty, between two unchanged lines or a file edge. The
/// n-th group of one file pairs with the n-th group of the other.
struct Group {
    start: usize,
    end: usize,
}

impl Group {
    fn first(changed: &[bool]) -> Self {
        let mut group = Self { start: 0, end: 0 };
        group.extend_down(changed);
        group
    }

    fn is_empty(&self) -> bool {
        self.start == self.end
    }

    fn range(&self) -> Range<usize> {
        self.start..self.end
    }

    fn extend_down(&mut self, changed: &[bool]) {
        while self.end < changed.len() && changed[self.end] {
            self.end += 1;
        }
    }

    fn extend_up(&mut self, changed: &[bool]) {
        while self.start > 0 && changed[self.start - 1] {
            self.start -= 1;
        }
    }

    fn next(&mut self, changed: &[bool]) -> bool {
        if self.end == changed.len() {
            return false;
        }
        self.start = self.end + 1;
        self.end = self.start;
        self.extend_down(changed);
        true
    }

    fn previous(&mut self, changed: &[bool]) -> bool {
        if self.start == 0 {
            return false;
        }
        self.end = self.start - 1;
        self.start = self.end;
        self.extend_up(changed);
        true
    }

    /// Move the group up one line when the line above equals its last line, merging with a
    /// group it reaches.
    fn slide_up(&mut self, changed: &mut [bool], lines: &[Token]) -> bool {
        if self.start == 0 || lines[self.start - 1] != lines[self.end - 1] {
            return false;
        }
        self.start -= 1;
        changed[self.start] = true;
        self.end -= 1;
        changed[self.end] = false;
        self.extend_up(changed);
        true
    }

    /// Move the group down one line when the line below equals its first line, merging with a
    /// group it reaches.
    fn slide_down(&mut self, changed: &mut [bool], lines: &[Token]) -> bool {
        if self.end == changed.len() || lines[self.start] != lines[self.end] {
            return false;
        }
        changed[self.start] = false;
        self.start += 1;
        changed[self.end] = true;
        self.end += 1;
        self.extend_down(changed);
        true
    }
}

/// Lines of one file with their changed marks.
type Marked<'a> = (&'a mut [bool], &'a [Token]);

/// Mark the changes between `before` and `after` with git's Myers diff. imara-diff's Myers is a
/// port of git's, with the same prefix and suffix trimming and discarding of unmatched lines.
fn myers(before: Marked<'_>, after: Marked<'_>, num_tokens: u32) {
    let ((removed, before), (added, after)) = (before, after);
    let mut diff = Diff::default();
    diff.compute_with(Algorithm::Myers, before, after, num_tokens);
    for (mark, n) in removed.iter_mut().zip(0..) {
        *mark = diff.is_removed(n);
    }
    for (mark, n) in added.iter_mut().zip(0..) {
        *mark = diff.is_added(n);
    }
}

/// git's `xdl_change_compact`, for a histogram diff. Each group of changed lines slides up and
/// down as far as it goes, merging with groups it meets, and ends at the lowest place where it
/// lines up with a change in the other file. A group that meets no change ends as low as
/// possible, or, given the `indents` of this file's lines, where git's indent heuristic places
/// it. A group that moved, facing a changed group in the other file, is diffed again with
/// Myers, which can find lines the two now share (git 2.54 and later).
fn compact(this: Marked<'_>, other: Marked<'_>, indents: Option<&[Option<u8>]>, num_tokens: u32) {
    // The asserts below check git's invariant: both files have the same number of
    // unchanged lines, so the groups between them pair up one to one, and a group that
    // slides moves its partner in the other file with it.
    const IN_STEP: &str = "groups in the two files stay in step";
    let (changed, lines) = this;
    let (other_changed, other_lines) = other;
    let mut g = Group::first(changed);
    let mut go = Group::first(other_changed);
    loop {
        if !g.is_empty() {
            let original = g.range();
            let (mut top_end, mut meets_other);
            loop {
                let size = g.end - g.start;
                while g.slide_up(changed, lines) {
                    assert!(go.previous(other_changed), "{IN_STEP}");
                }
                top_end = g.end;
                meets_other = !go.is_empty();
                while g.slide_down(changed, lines) {
                    assert!(go.next(other_changed), "{IN_STEP}");
                    meets_other |= !go.is_empty();
                }
                if size == g.end - g.start {
                    break;
                }
            }
            if g.end != top_end {
                if meets_other {
                    while go.is_empty() {
                        assert!(
                            g.slide_up(changed, lines),
                            "a group that met a change can reach it again"
                        );
                        assert!(go.previous(other_changed), "{IN_STEP}");
                    }
                } else if let Some(indents) = indents {
                    let end = indent_end(indents, &g, top_end);
                    while g.end > end {
                        assert!(g.slide_up(changed, lines), "a group slides back up to its top");
                        assert!(go.previous(other_changed), "{IN_STEP}");
                    }
                }
            }
            if !go.is_empty() && g.range() != original {
                myers(
                    (&mut changed[g.range()], &lines[g.range()]),
                    (&mut other_changed[go.range()], &other_lines[go.range()]),
                    num_tokens,
                );
            }
        }
        if !g.next(changed) {
            break;
        }
        assert!(go.next(other_changed), "{IN_STEP}");
    }
}

/// git's `get_indent`: the columns of whitespace before a line's first other character, tabs to
/// the next multiple of [`TAB_WIDTH`] and capped at [`MAX_INDENT`]; `None` for a blank line.
/// Whitespace is git's: space, tab, `\r` and `\n`; the last two take no column.
pub(crate) fn indent(line: &str) -> Option<u8> {
    let mut columns = 0;
    for byte in line.bytes() {
        match byte {
            b' ' => columns += 1,
            b'\t' => columns += TAB_WIDTH - columns % TAB_WIDTH,
            b'\n' | b'\r' => {}
            _ => return Some(columns),
        }
        if columns >= MAX_INDENT {
            return Some(MAX_INDENT);
        }
    }
    None
}

const TAB_WIDTH: u8 = 8;
const MAX_INDENT: u8 = 200;

/// The indent heuristic slides a group over at most this many lines.
const MAX_SLIDING: usize = 100;
/// Blank lines counted on each side of a split; past this many, the indent there counts as 0.
const MAX_BLANKS: i32 = 20;
/// The indent of a blank line, or of a line past either end of the file.
const BLANK: i32 = -1;

// git's weights for a split's score, tuned on a corpus of real diffs.
const START_OF_FILE_PENALTY: i32 = 1;
const END_OF_FILE_PENALTY: i32 = 21;
const TOTAL_BLANK_WEIGHT: i32 = -30;
const POST_BLANK_WEIGHT: i32 = 6;
const RELATIVE_INDENT_PENALTY: i32 = -4;
const RELATIVE_INDENT_WITH_BLANK_PENALTY: i32 = 10;
const RELATIVE_OUTDENT_PENALTY: i32 = 24;
const RELATIVE_OUTDENT_WITH_BLANK_PENALTY: i32 = 17;
const RELATIVE_DEDENT_PENALTY: i32 = 23;
const RELATIVE_DEDENT_WITH_BLANK_PENALTY: i32 = 17;
const INDENT_WEIGHT: i32 = 60;

/// git's indent heuristic: of the ends from `earliest_end` to the group's end, the one whose
/// two edges score lowest; the lowest such end on a tie.
fn indent_end(indents: &[Option<u8>], g: &Group, earliest_end: usize) -> usize {
    let size = g.end - g.start;
    let first = earliest_end.max(g.start.saturating_sub(1)).max(g.end.saturating_sub(MAX_SLIDING));
    let mut best: Option<(usize, Score)> = None;
    for end in first..=g.end {
        let score = Split::at(indents, end).score() + Split::at(indents, end - size).score();
        if best.is_none_or(|(_, best)| score.against(best) <= 0) {
            best = Some((end, score));
        }
    }
    best.map_or(g.end, |(end, _)| end)
}

/// What surrounds a split between lines: git's `split_measurement`.
struct Split {
    /// The split falls after the last line.
    end_of_file: bool,
    /// The indent of the line after the split.
    indent: i32,
    /// Blank lines just above the split, up to [`MAX_BLANKS`].
    pre_blank: i32,
    /// The indent of the nearest line above the split that is not blank.
    pre_indent: i32,
    /// Blank lines after the line after the split, up to [`MAX_BLANKS`].
    post_blank: i32,
    /// The indent of the nearest line that is not blank after the line after the split.
    post_indent: i32,
}

impl Split {
    /// The split before line `at`.
    fn at(indents: &[Option<u8>], at: usize) -> Self {
        let level = |line: usize| indents[line].map_or(BLANK, i32::from);
        let nearest = |lines: &mut dyn Iterator<Item = usize>| {
            let mut blank = 0;
            for line in lines {
                let indent = level(line);
                if indent != BLANK {
                    return (blank, indent);
                }
                blank += 1;
                if blank == MAX_BLANKS {
                    return (blank, 0);
                }
            }
            (blank, BLANK)
        };
        let end_of_file = at >= indents.len();
        let (pre_blank, pre_indent) = nearest(&mut (0..at).rev());
        let (post_blank, post_indent) = nearest(&mut (at + 1..indents.len()));
        Self {
            end_of_file,
            indent: if end_of_file { BLANK } else { level(at) },
            pre_blank,
            pre_indent,
            post_blank,
            post_indent,
        }
    }

    /// git's `score_add_split`.
    fn score(&self) -> Score {
        let mut penalty = 0;
        if self.pre_indent == BLANK && self.pre_blank == 0 {
            penalty += START_OF_FILE_PENALTY;
        }
        if self.end_of_file {
            penalty += END_OF_FILE_PENALTY;
        }
        let post_blank = if self.indent == BLANK { 1 + self.post_blank } else { 0 };
        let total_blank = self.pre_blank + post_blank;
        penalty += TOTAL_BLANK_WEIGHT * total_blank + POST_BLANK_WEIGHT * post_blank;
        let indent = if self.indent == BLANK { self.post_indent } else { self.indent };
        let blanks = total_blank != 0;
        let weight = |with_blank, without| if blanks { with_blank } else { without };
        if indent != BLANK && self.pre_indent != BLANK {
            penalty += match indent.cmp(&self.pre_indent) {
                Ordering::Equal => 0,
                Ordering::Greater => {
                    weight(RELATIVE_INDENT_WITH_BLANK_PENALTY, RELATIVE_INDENT_PENALTY)
                }
                // A line indented less than the one above, before one indented more, likely
                // starts a block; otherwise it likely ends one.
                Ordering::Less if self.post_indent != BLANK && self.post_indent > indent => {
                    weight(RELATIVE_OUTDENT_WITH_BLANK_PENALTY, RELATIVE_OUTDENT_PENALTY)
                }
                Ordering::Less => {
                    weight(RELATIVE_DEDENT_WITH_BLANK_PENALTY, RELATIVE_DEDENT_PENALTY)
                }
            };
        }
        Score { indent, penalty }
    }
}

/// git's `split_score`: lower is better.
#[derive(Clone, Copy)]
struct Score {
    /// The sum of the splits' indents, a blank one counting -1.
    indent: i32,
    penalty: i32,
}

impl Score {
    /// git's `score_cmp`: below 0 when `self` is better than `other`.
    fn against(self, other: Self) -> i32 {
        let indent = match self.indent.cmp(&other.indent) {
            Ordering::Less => -1,
            Ordering::Equal => 0,
            Ordering::Greater => 1,
        };
        INDENT_WEIGHT * indent + self.penalty - other.penalty
    }
}

impl Add for Score {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self { indent: self.indent + other.indent, penalty: self.penalty + other.penalty }
    }
}

fn hunks(removed: &[bool], added: &[bool]) -> Vec<Hunk> {
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    loop {
        while i < removed.len() && j < added.len() && !removed[i] && !added[j] {
            i += 1;
            j += 1;
        }
        let (before_start, after_start) = (i, j);
        while i < removed.len() && removed[i] {
            i += 1;
        }
        while j < added.len() && added[j] {
            j += 1;
        }
        if (i, j) == (before_start, after_start) {
            return out;
        }
        out.push(Hunk { before: before_start..i, after: after_start..j });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use imara_diff::InternedInput;
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    fn lines(before: &str, after: &str) -> Vec<Hunk> {
        let mut input = InternedInput::default();
        input.update_before(before.split_inclusive('\n'));
        input.update_after(after.split_inclusive('\n'));
        diff(&input.before, &input.after, input.interner.num_tokens(), Placement::Lowest)
    }

    fn hunk(before: Range<usize>, after: Range<usize>) -> Hunk {
        Hunk { before, after }
    }

    fn repeat(line: &str, times: usize) -> String {
        line.repeat(times)
    }

    // Expected hunks from `git diff --no-index --histogram --no-indent-heuristic -U0`, git 2.56.

    #[test]
    fn empty_and_identical_inputs() {
        assert_eq!(lines("a\nb\nc\n", "a\nb\nc\n"), []);
        assert_eq!(lines("", ""), []);
        assert_eq!(lines("", "a\nb\n"), [hunk(0..0, 0..2)]);
        assert_eq!(lines("a\nb\n", ""), [hunk(0..2, 0..0)]);
    }

    #[test]
    fn anchors_on_the_first_rarest_run_without_stripping_the_common_prefix() {
        // Stripping the shared `a` first would anchor on `a b` at lines 2..4 of both and
        // replace `R` with `b`. git anchors `a b` at base 2..4 on `a b` at 0..2.
        assert_eq!(lines("a\nR\na\nb\n", "a\nb\na\nb\n a\n"), [hunk(1..3, 1..1), hunk(4..4, 2..5)]);
    }

    #[test]
    fn a_group_merged_while_sliding_is_diffed_again() {
        assert_eq!(lines("a\nb\n", "c\nb\na\nd\ne\nb\n"), [hunk(0..0, 0..2), hunk(1..1, 3..5)]);
    }

    #[test]
    fn lines_commoner_than_the_best_anchor_are_not_tried() {
        // After anchoring on `a` (once in before), `c` and `b` (twice) are skipped, although
        // `c b` would be a longer run.
        assert_eq!(
            lines("a\nb\nc\nc\nb\n", "x\nc\na\nc\nb\n"),
            [hunk(0..0, 0..2), hunk(1..3, 3..3)]
        );
    }

    #[test]
    fn occurrences_inside_a_matched_run_are_not_tried() {
        assert_eq!(
            lines("u\nb\nb\nb\nu\n", "x\nb\nb\nu\nb\nb\n"),
            [hunk(0..0, 0..3), hunk(3..5, 6..6)]
        );
    }

    #[test]
    fn an_occurrence_right_after_a_matched_run_is_tried() {
        // From `git diff --histogram --no-indent-heuristic`. The run on the first `b` ends where
        // the second `b` starts, and that `b` holds the better anchor.
        assert_eq!(lines("a\nb\nb\na\n", "b\na\nb\n"), [hunk(0..2, 0..0), hunk(4..4, 2..3)]);
    }

    #[test]
    fn the_scan_of_after_resumes_past_each_matched_run() {
        assert_eq!(
            lines("b\na\nu\na\nu\nu\na\n", "b\nu\nu\nu\na\nu\n"),
            [hunk(1..2, 1..3), hunk(5..7, 6..6)]
        );
    }

    #[test]
    fn swapped_lines() {
        assert_eq!(lines("p\nq\nr\n", "r\nq\np\n"), [hunk(0..2, 0..0), hunk(3..3, 1..3)]);
    }

    #[test]
    fn insertions_and_deletions_slide_as_far_down_as_they_go() {
        assert_eq!(lines("x\na\nb\n", "x\na\nb\na\nb\n"), [hunk(3..3, 3..5)]);
        assert_eq!(lines("a\nb\nc\nb\nc\n", "a\nb\nc\nX\nb\nc\nb\nc\n"), [hunk(3..3, 3..6)]);
        assert_eq!(lines("c\na\nb\na\nb\nd\n", "c\na\nb\nd\n"), [hunk(3..5, 3..3)]);
    }

    #[test]
    fn a_sliding_group_stops_where_it_lines_up_with_a_change_on_the_other_side() {
        // The deletion of one `x` could sit at line 0 or 1; at 0 it pairs with the insertion
        // of `y` and the two form one change.
        assert_eq!(lines("x\nx\n", "y\nx\n"), [hunk(0..1, 0..1)]);
    }

    #[test]
    fn a_moved_group_is_diffed_again() {
        // Without the re-diff (git before 2.54) the result is one hunk 2..6 -> 2..6.
        assert_eq!(
            lines("x\na\na\nb\nc\na\nb\nc\n", "x\na\n a\n b\nc\n a\nb\nc\n"),
            [hunk(2..4, 2..4), hunk(5..6, 5..6)]
        );
    }

    #[test]
    fn lines_up_to_the_chain_limit_still_anchor() {
        // 64 copies of x on each side.
        let before = format!("{}p\n{}", repeat("x\n", 32), repeat("x\n", 32));
        let after = format!("{}q\n{}", repeat("x\n", 31), repeat("x\n", 33));
        assert_eq!(lines(&before, &after), [hunk(31..31, 31..63), hunk(32..64, 64..64)]);
    }

    #[test]
    fn lines_above_the_chain_limit_fall_back_to_myers() {
        // 65 copies of x on each side: no line is rare enough to anchor on.
        let before = format!("{}p\n{}", repeat("x\n", 33), repeat("x\n", 32));
        let after = format!("{}q\n{}", repeat("x\n", 32), repeat("x\n", 33));
        assert_eq!(lines(&before, &after), [hunk(32..32, 32..33), hunk(33..34, 34..34)]);
    }

    #[test]
    fn a_later_run_one_line_longer_than_a_unique_anchor_replaces_it() {
        // `A B` anchors first with lines unique in before; `C D E`, one line longer, ends on
        // the last line of after and must still be found.
        assert_eq!(
            lines("C\nD\nE\nx\nA\nB\n", "A\nB\ny\nC\nD\nE\n"),
            [hunk(0..0, 0..3), hunk(3..6, 6..6)]
        );
    }

    #[test]
    fn a_region_after_an_anchor_counts_only_its_own_lines() {
        // After the `k` anchor, `b` occurs once in the region after it, though twice in the
        // file: it anchors there, and the rarer-looking `c` does not replace it.
        assert_eq!(
            lines("b\nk1\nk2\nk3\nc\nb\n", "x\nk1\nk2\nk3\nb\nc\n"),
            [hunk(0..1, 0..1), hunk(4..5, 4..4), hunk(6..6, 5..6)]
        );
    }

    /// git's histogram as `xhistogram.c` runs it: each region fills its own table and scans
    /// all of `after`'s region. The fast path must pick the same anchor in every region.
    fn reference(before: &str, after: &str) -> Vec<Hunk> {
        let mut input = InternedInput::default();
        input.update_before(before.split_inclusive('\n'));
        input.update_after(after.split_inclusive('\n'));
        let (before, after, num_tokens) =
            (&input.before[..], &input.after[..], input.interner.num_tokens());
        let mut removed = vec![false; before.len()];
        let mut added = vec![false; after.len()];
        let mut regions = vec![(0..before.len(), 0..after.len())];
        let mut table = Occurrences::new(num_tokens, before.len());
        while let Some((a, b)) = regions.pop() {
            if a.is_empty() || b.is_empty() {
                removed[a].fill(true);
                added[b].fill(true);
                continue;
            }
            table.fill(before, &a);
            match reference_anchor(&table, before, after, &a, &b) {
                Anchor::Run { a: run_a, b: run_b } => {
                    regions.push((a.start..run_a.start, b.start..run_b.start));
                    regions.push((run_a.end..a.end, run_b.end..b.end));
                }
                Anchor::None => {
                    removed[a].fill(true);
                    added[b].fill(true);
                }
                Anchor::TooCommon => myers(
                    (&mut removed[a.clone()], &before[a]),
                    (&mut added[b.clone()], &after[b]),
                    num_tokens,
                ),
            }
        }
        compact((&mut removed, before), (&mut added, after), None, num_tokens);
        compact((&mut added, after), (&mut removed, before), None, num_tokens);
        hunks(&removed, &added)
    }

    fn reference_anchor(
        table: &Occurrences,
        before: &[Token],
        after: &[Token],
        a: &Range<usize>,
        b: &Range<usize>,
    ) -> Anchor {
        let count = |i: usize| table.of(before[i]).len();
        let mut best = None;
        let (mut best_len, mut best_count, mut shared) = (1, MAX_CHAIN_LENGTH + 1, false);
        let mut b_at = b.start;
        while b_at < b.end {
            let mut b_next = b_at + 1;
            let positions = table.of(after[b_at]);
            shared |= !positions.is_empty();
            if !positions.is_empty() && positions.len() <= best_count {
                let mut k = 0;
                while let Some(&start) = positions.get(k) {
                    let mut rarest = positions.len();
                    let (mut a_start, mut b_start) = (start, b_at);
                    while a_start > a.start
                        && b_start > b.start
                        && before[a_start - 1] == after[b_start - 1]
                    {
                        a_start -= 1;
                        b_start -= 1;
                        rarest = if rarest > 1 { rarest.min(count(a_start)) } else { rarest };
                    }
                    let (mut a_end, mut b_end) = (start + 1, b_at + 1);
                    while a_end < a.end && b_end < b.end && before[a_end] == after[b_end] {
                        rarest = if rarest > 1 { rarest.min(count(a_end)) } else { rarest };
                        a_end += 1;
                        b_end += 1;
                    }
                    b_next = b_next.max(b_end);
                    if best_len < a_end - a_start || rarest < best_count {
                        best = Some((a_start..a_end, b_start..b_end));
                        (best_len, best_count) = (a_end - a_start, rarest);
                    }
                    k += positions[k..].iter().take_while(|&&p| p < a_end).count();
                }
            }
            b_at = b_next;
        }
        match best {
            _ if shared && best_count > MAX_CHAIN_LENGTH => Anchor::TooCommon,
            Some((a, b)) => Anchor::Run { a, b },
            None => Anchor::None,
        }
    }

    // Properties

    const PROPTEST_SEED: u64 = 0x4157_0000;
    const PROPTEST_CASES: u32 = 512;

    fn file_strategy() -> impl Strategy<Value = String> {
        prop::collection::vec(prop::sample::select(vec!["a\n", "b\n", "c\n", "}\n", "\n"]), 0..24)
            .prop_map(|lines| lines.concat())
    }

    proptest! {
        #![proptest_config(Config {
            cases: PROPTEST_CASES,
            rng_seed: RngSeed::Fixed(PROPTEST_SEED),
            ..Config::default()
        })]

        #[test]
        fn hunks_are_ordered_non_empty_and_rebuild_after(
            before in file_strategy(),
            after in file_strategy(),
        ) {
            let (b, a): (Vec<&str>, Vec<&str>) =
                (before.split_inclusive('\n').collect(), after.split_inclusive('\n').collect());
            let mut out = String::new();
            let (mut at_b, mut at_a) = (0, 0);
            for h in lines(&before, &after) {
                prop_assert!(!h.before.is_empty() || !h.after.is_empty(), "empty hunk");
                prop_assert!(h.before.start >= at_b && h.after.start >= at_a, "out of order");
                prop_assert_eq!(h.before.start - at_b, h.after.start - at_a);
                prop_assert_eq!(&b[at_b..h.before.start], &a[at_a..h.after.start]);
                out.extend(b[at_b..h.before.start].iter().copied());
                out.extend(a[h.after.clone()].iter().copied());
                (at_b, at_a) = (h.before.end, h.after.end);
            }
            prop_assert_eq!(&b[at_b..], &a[at_a..]);
            out.extend(b[at_b..].iter().copied());
            prop_assert_eq!(out, after);
        }

        #[test]
        fn hunks_match_the_reference_scan(edits in edited_strategy()) {
            let (before, after) = edits;
            prop_assert_eq!(lines(&before, &after), reference(&before, &after));
        }
    }

    /// A file and an edited copy: long shared runs between scattered edits, built from
    /// common lines and lines that are rare or unique.
    fn edited_strategy() -> impl Strategy<Value = (String, String)> {
        #[derive(Clone, Copy, Debug)]
        enum Edit {
            Keep,
            Remove,
            Replace,
            Insert,
        }
        let line = prop_oneof![
            prop::sample::select(vec!["a\n", "b\n", "}\n", "\n"]).prop_map(str::to_owned),
            (0..EDITED_RARE_LINES).prop_map(|n| format!("u{n}\n")),
        ];
        let edit = prop_oneof![
            EDITED_KEEP_WEIGHT => Just(Edit::Keep),
            1 => Just(Edit::Remove),
            1 => Just(Edit::Replace),
            1 => Just(Edit::Insert),
        ];
        prop::collection::vec((line.clone(), line, edit), 0..EDITED_MAX_LINES).prop_map(|steps| {
            let (mut before, mut after) = (String::new(), String::new());
            for (line, other, edit) in steps {
                match edit {
                    Edit::Keep => (before.push_str(&line), after.push_str(&line)),
                    Edit::Remove => (before.push_str(&line), ()),
                    Edit::Replace => (before.push_str(&line), after.push_str(&other)),
                    Edit::Insert => ((), after.push_str(&line)),
                };
            }
            (before, after)
        })
    }

    /// Lines `u0` to `u39`: unique in a short file, repeated a few times in a long one.
    const EDITED_RARE_LINES: u8 = 40;
    const EDITED_MAX_LINES: usize = 120;
    /// Kept lines against each kind of edit, for runs several lines long.
    const EDITED_KEEP_WEIGHT: u32 = 6;
}
