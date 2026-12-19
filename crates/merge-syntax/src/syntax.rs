//! The top panes' syntax colours as capture spans per line (`docs/DESIGN.md` §F4, §F6.3).
//!
//! A tree-sitter tree costs about 90 bytes per byte of text, so a whole 100k-line input does
//! not fit the memory target. The text parses in chunks of about [`CHUNK_LINES`] lines
//! instead, each cut before a top-level line, and only the spans stay. A span keeps every
//! capture over it, outermost first, up to [`CAPTURE_DEPTH`]; the theme merges their styles
//! in that order, so an inner capture the theme leaves unstyled keeps its outer colour. Of
//! two captures of the same node, the first counts. Captures merge in order of where they
//! start, the text's own before injected ones.
//!
//! A grammar's injections parse too, one level deep: Rust's macro bodies parse as Rust, and
//! HTML's scripts as JavaScript once [`Grammar::inject`] gives it that grammar. In an injected
//! parse, a capture that starts inside the previous one is skipped, unless its pattern sets
//! `highlight.allow-overlap`. Injections of languages without a grammar are left plain. A
//! pattern names its language with `injection.language`, or captures the name in the text,
//! as a fence's info string does; a resolver maps such a name to a grammar's. A combined
//! injection parses the ranges of all its matches as one text. Inline Markdown, as the
//! editors parse it, leaves out ranges with no markup and keeps the bytes between the rest.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::{Arc, Condvar, LockResult, Mutex, MutexGuard, OnceLock, PoisonError};

use merge_core::text::Text;
use tree_sitter::{Language, Node, Parser, Query, QueryCursor, StreamingIterator as _};

/// Lines per chunk, before the cut moves on to the next top-level line.
pub const CHUNK_LINES: usize = 2000;
/// Captures a span keeps, innermost last. A deeper nest drops its outermost captures.
pub const CAPTURE_DEPTH: usize = 3;
/// An empty capture slot.
const NO_CAPTURE: u16 = u16::MAX;
const NO_CAPTURES: [u16; CAPTURE_DEPTH] = [NO_CAPTURE; CAPTURE_DEPTH];

/// A grammar and its compiled highlight query.
#[derive(Debug)]
pub struct Grammar {
    language: Language,
    name: Box<str>,
    query: Query,
    injections: Option<Injections>,
    /// The grammars of other languages its injections name. Their captures follow the
    /// grammar's own in [`Span::captures`], in this order.
    injected: Vec<Injected>,
    /// Maps a captured language name that names no injected grammar to one that does.
    resolver: Option<Resolver>,
}

/// The injection patterns, their content capture, and the capture that names a language.
#[derive(Debug)]
struct Injections {
    query: Query,
    content: u32,
    language: Option<u32>,
}

/// The longest language name a capture gives, in bytes, as in the editors. A longer capture
/// names no language.
pub const MAX_LANGUAGE_BYTES: usize = 64;
/// The editors' name of the inline Markdown grammar, whose injections take [`includes`] and
/// [`joined_ranges`].
const MARKDOWN_INLINE: &str = "markdown_inline";
/// The bytes that can start inline Markdown markup, as the editors list them.
const MARKDOWN_INLINE_TRIGGERS: &[u8] = b"*_`[]()<>!~$";

/// Maps a language name a capture gives to the name of a grammar that parses it.
pub type Resolver = fn(&str) -> Option<&'static str>;

/// Builds the grammar of an injected language, named by its name, on first use.
pub type Builder = fn(&str) -> Option<Grammar>;

/// The capture indexes a lazily built grammar reserves. One with more captures shows plain.
pub const LAZY_CAPTURES: usize = 1024;

/// Another language's grammar, the index its first capture takes, and the indexes it holds.
#[derive(Debug)]
struct Injected {
    name: Box<str>,
    grammar: InjectedGrammar,
    first: u16,
    captures: usize,
}

#[derive(Debug)]
enum InjectedGrammar {
    Built(Arc<Grammar>),
    /// Built on first use; none when it does not build or holds too many captures.
    Lazy(Builder, OnceLock<Option<Arc<Grammar>>>),
}

impl Injected {
    /// The grammar, built now if it is lazy and not built yet.
    fn grammar(&self) -> Option<&Grammar> {
        match &self.grammar {
            InjectedGrammar::Built(grammar) => Some(grammar),
            InjectedGrammar::Lazy(build, cell) => cell
                .get_or_init(|| {
                    let grammar = build(&self.name)?;
                    let captures = grammar.capture_count();
                    if captures > LAZY_CAPTURES {
                        tracing::warn!(
                            captures,
                            name = &*self.name,
                            "an injected grammar has too many captures; it shows plain"
                        );
                        return None;
                    }
                    Some(Arc::new(grammar))
                })
                .as_deref(),
        }
    }

    /// The grammar if it is built.
    fn built(&self) -> Option<&Grammar> {
        match &self.grammar {
            InjectedGrammar::Built(grammar) => Some(grammar),
            InjectedGrammar::Lazy(_, cell) => cell.get()?.as_deref(),
        }
    }
}

const CONTENT: &str = "injection.content";
const LANGUAGE: &str = "injection.language";
const COMBINED: &str = "injection.combined";
const ALLOW_OVERLAP: &str = "highlight.allow-overlap";

#[derive(Debug, thiserror::Error)]
pub enum GrammarError {
    #[error("the highlight query does not compile")]
    Query(#[source] tree_sitter::QueryError),
    #[error("the injection query does not compile")]
    Injections(#[source] tree_sitter::QueryError),
    #[error("the highlight query has {0} captures, more than a span can name")]
    Captures(usize),
    #[error("the grammar does not suit the linked tree-sitter")]
    Version(#[source] tree_sitter::LanguageError),
}

impl Grammar {
    /// The grammar `name`, with its highlight and injection queries. An empty injection
    /// query injects nothing.
    ///
    /// # Errors
    ///
    /// `language` does not suit the linked tree-sitter, a query does not compile for it, or
    /// the highlight query has more captures than a [`Span`] names.
    pub fn new(
        language: Language,
        name: &str,
        highlights: &str,
        injections: &str,
    ) -> Result<Self, GrammarError> {
        Parser::new().set_language(&language).map_err(GrammarError::Version)?;
        let query = Query::new(&language, highlights).map_err(GrammarError::Query)?;
        let count = query.capture_names().len();
        if count >= usize::from(NO_CAPTURE) {
            return Err(GrammarError::Captures(count));
        }
        let injections = if injections.trim().is_empty() {
            None
        } else {
            let query = Query::new(&language, injections).map_err(GrammarError::Injections)?;
            let language = query.capture_index_for_name(LANGUAGE);
            query.capture_index_for_name(CONTENT).map(|content| Injections {
                query,
                content,
                language,
            })
        };
        Ok(Self {
            language,
            name: name.into(),
            query,
            injections,
            injected: Vec::new(),
            resolver: None,
        })
    }

    /// The parser language of this grammar.
    pub(crate) fn language(&self) -> &Language {
        &self.language
    }

    /// Map the language names the text gives through `resolver`.
    pub fn set_resolver(&mut self, resolver: Resolver) {
        self.resolver = Some(resolver);
    }

    /// Whether an injection takes its language from the text, so any grammar may be named.
    #[must_use]
    pub fn names_languages(&self) -> bool {
        self.injections.as_ref().is_some_and(|injections| injections.language.is_some())
    }

    /// Parse the injections of `name` with `grammar`'s highlight query. `grammar`'s own
    /// injections do not run.
    ///
    /// # Errors
    ///
    /// With `grammar`'s captures, the grammar has more than a [`Span`] names. It keeps the
    /// grammars injected before.
    pub fn inject(&mut self, name: &str, grammar: Arc<Grammar>) -> Result<(), GrammarError> {
        let captures = grammar.query.capture_names().len();
        self.push_injected(name, InjectedGrammar::Built(grammar), captures)
    }

    /// Parse the injections of `name` with the grammar `build` gives, built the first time
    /// a parse needs it, which reserves [`LAZY_CAPTURES`] capture indexes.
    ///
    /// # Errors
    ///
    /// With the reserved indexes, the grammar has more captures than a [`Span`] names. It
    /// keeps the grammars injected before.
    pub fn inject_lazy(&mut self, name: &str, build: Builder) -> Result<(), GrammarError> {
        self.push_injected(name, InjectedGrammar::Lazy(build, OnceLock::new()), LAZY_CAPTURES)
    }

    fn push_injected(
        &mut self,
        name: &str,
        grammar: InjectedGrammar,
        captures: usize,
    ) -> Result<(), GrammarError> {
        let first = self.capture_count();
        let total = first + captures;
        if total >= usize::from(NO_CAPTURE) {
            return Err(GrammarError::Captures(total));
        }
        self.injected.push(Injected {
            name: name.into(),
            grammar,
            first: u16::try_from(first).map_err(|_| GrammarError::Captures(total))?,
            captures,
        });
        Ok(())
    }

    /// The other languages the injection patterns name, each once, in pattern order.
    pub fn injected_languages(&self) -> impl Iterator<Item = &str> {
        let query = self.injections.as_ref().map(|injections| &injections.query);
        let patterns = query.map_or(0, Query::pattern_count);
        let mut seen = Vec::new();
        (0..patterns)
            .filter_map(move |pattern| injected_language(query?, pattern).0)
            .filter(|&name| name != &*self.name)
            .filter(move |&name| {
                let first = !seen.contains(&name);
                seen.push(name);
                first
            })
    }

    /// The name of capture `capture`, as a [`Span::captures`] gives it.
    #[must_use]
    pub fn capture_name(&self, capture: usize) -> Option<&str> {
        let own = self.query.capture_names();
        if let Some(&name) = own.get(capture) {
            return Some(name);
        }
        let injected =
            self.injected.iter().rev().find(|injected| usize::from(injected.first) <= capture)?;
        let names = injected.built()?.query.capture_names();
        names.get(capture - usize::from(injected.first)).copied()
    }

    /// Capture indexes of the grammar and its injected grammars.
    fn capture_count(&self) -> usize {
        self.injected.last().map_or(self.query.capture_names().len(), |last| {
            usize::from(last.first) + last.captures
        })
    }

    /// The grammar of the language `name`, through the resolver when no grammar has that
    /// name, with the grammar's name and its first capture index.
    fn resolve<'a>(&'a self, name: &'a str) -> Option<(&'a str, &'a Self, u16)> {
        let named =
            |name: &'a str| self.injecting(name).map(|(grammar, first)| (name, grammar, first));
        named(name).or_else(|| named((self.resolver?)(name)?))
    }

    /// The grammar that parses an injection of `name`, and the index its first capture takes.
    fn injecting(&self, name: &str) -> Option<(&Self, u16)> {
        if name == &*self.name {
            return Some((self, 0));
        }
        let injected = self.injected.iter().find(|injected| &*injected.name == name)?;
        Some((injected.grammar()?, injected.first))
    }
}

/// A run of one set of captures in bytes of its line, terminator excluded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    stack: [u16; CAPTURE_DEPTH],
}

impl Span {
    #[must_use]
    pub fn range(self) -> Range<usize> {
        self.start as usize..self.end as usize
    }

    /// The captures over the span, outermost first.
    pub fn captures(self) -> impl Iterator<Item = usize> {
        self.stack.into_iter().take_while(|&capture| capture != NO_CAPTURE).map(usize::from)
    }
}

/// Put `capture` innermost on a byte's stack, dropping the outermost when it is full.
fn push(stack: &mut [u16; CAPTURE_DEPTH], capture: u16) {
    if let Some(free) = stack.iter().position(|&slot| slot == NO_CAPTURE) {
        stack[free] = capture;
    } else {
        stack.rotate_left(1);
        stack[CAPTURE_DEPTH - 1] = capture;
    }
}

/// Every line's spans, in one buffer.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LineSpans {
    /// Line n's spans end at `ends[n]`.
    ends: Vec<u32>,
    spans: Vec<Span>,
}

impl LineSpans {
    /// Line `n`'s spans, sorted and disjoint; none past the last line.
    #[must_use]
    pub fn line(&self, n: usize) -> &[Span] {
        let Some(&end) = self.ends.get(n) else {
            return &[];
        };
        let start = n.checked_sub(1).map_or(0, |before| self.ends[before]);
        &self.spans[start as usize..end as usize]
    }

    /// Lines `lines` become `count` lines without spans; the lines after them follow. Lines
    /// past the last line count as having none.
    pub fn splice(&mut self, lines: Range<usize>, count: usize) {
        let total = self.ends.len();
        let lines = lines.start.min(total)..lines.end.min(total).max(lines.start.min(total));
        let span_start = |n: usize| n.checked_sub(1).map_or(0, |before| self.ends[before]);
        let (first, last) = (span_start(lines.start), span_start(lines.end));
        self.spans.drain(first as usize..last as usize);
        self.ends.splice(lines.clone(), std::iter::repeat_n(first, count));
        let removed = last - first;
        self.ends[lines.start + count..].iter_mut().for_each(|end| *end -= removed);
    }

    /// `lines` lines with one span, of no capture, at `bytes` of line `line`.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn with_span_on(lines: usize, line: usize, bytes: Range<u32>) -> Self {
        let mut spans = Self::default();
        for n in 0..lines {
            if n == line {
                spans.spans.push(Span { start: bytes.start, end: bytes.end, stack: NO_CAPTURES });
            }
            spans.end_line();
        }
        spans
    }

    fn end_line(&mut self) {
        let end = u32::try_from(self.spans.len()).unwrap_or(u32::MAX);
        self.ends.push(end);
    }
}

/// The spans of every line of `text` under `grammar`, parsed a chunk at a time. The chunks
/// are those of [`chunk_starts`], less the cuts that [`clean_starts`] takes out.
#[must_use]
pub fn highlight(grammar: &Grammar, text: &Text, chunk_lines: usize) -> LineSpans {
    let mut parser = parser(grammar);
    let count = text.line_count();
    let mut spans = LineSpans { ends: Vec::with_capacity(count), spans: Vec::new() };
    let starts = clean_starts(grammar, text, chunk_starts(text, chunk_lines), count);
    let ends = starts.iter().skip(1).copied().chain([count]);
    for (start, end) in starts.iter().copied().zip(ends) {
        highlight_chunk(grammar, &mut parser, text.span(start..end), &mut spans);
    }
    spans
}

/// The most chunks one check parses as one span, to find whether a cut falls inside a node.
pub const CHECK_CHUNKS: usize = 4;

/// The chunks in the shortest span that can show a node across a cut: the chunk before the
/// cut and the chunk after it.
const PAIR_CHUNKS: usize = 2;

/// After this many cuts in a row stay without proof, each check parses spans of
/// [`PAIR_CHUNKS`] chunks at most, until a cut is proven.
pub const UNPROVEN_RUN: usize = 2;

/// The bytes of unproven text after which the lookalike search stops its check
/// ([`SharedCheck::get_until`]). Unproven text is a chunk with a parse error of its own,
/// or a chunk before a cut that stays without proof. A string longer than
/// [`CHECK_CHUNKS`] chunks is unproven, and so are the chunks inside it. A chunk with an error costs two or
/// three chunk parses, about 70 ms for each 100 KiB (release build).
pub const UNPROVEN_BYTES: usize = 1024 * 1024;

/// `starts`, the first lines of the chunks of `text` in rising order, without the cuts that
/// fall inside a node of `grammar`, such as a comment or a string. The end of each chunk
/// that starts at or before line `through` is checked, from the top. Each check parses from
/// a clean line: the start of a chunk, or a line where a top-level node starts. A span from
/// a clean line to the next cut that parses without an error ends clean. A span with an
/// error parses with the chunk after it, and the top-level nodes that cross the cut between
/// them decide:
///
/// - No node crosses the cut: the error is the code's, and the cut stays.
/// - Each node across the cut parses without an error: the cut, and each later cut that
///   these nodes cross, goes. The check continues from the last line after these nodes that
///   starts outside each top-level node, before the next cut, up to the start of the first
///   node with an error. Each join thus parses about two chunks. After [`CHECK_CHUNKS`] joins in a row
///   with no such line, the next cut stays, so the work stays linear in the text.
/// - A node across the cut has an error: the span takes one more chunk, up to
///   [`CHECK_CHUNKS`]. Past that, the cut stays. After [`UNPROVEN_RUN`] such cuts in a row,
///   the span takes no more chunks until a cut is proven.
///
/// A chunk has an error of its own when its cut stays and the parse has an error before
/// the cut. The check adds the bytes of these chunks and of the chunks before unproven
/// cuts. It gives the cut where the sum reaches [`UNPROVEN_BYTES`].
///
/// After a chunk with an error, the check parses the span of two chunks first. It parses
/// the chunk alone only when a node crosses the cut. The verdicts stay the same.
#[must_use]
pub fn clean_starts(
    grammar: &Grammar,
    text: &Text,
    starts: Vec<usize>,
    through: usize,
) -> Vec<usize> {
    checked_starts(grammar, text, starts, through).starts
}

/// The chunks of a text after a check of their cuts ([`checked_starts`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// The first line of each chunk.
    pub starts: Vec<usize>,
    /// The first cut that stays with no proof that it falls outside each node: a node
    /// across it has an error in each span up to [`CHECK_CHUNKS`] chunks, or up to
    /// two chunks after [`UNPROVEN_RUN`] such cuts, or [`CHECK_CHUNKS`] joins in a row leave
    /// no clean line before it. The chunks from this
    /// cut on can parse otherwise than the whole text. None when each checked cut is clean.
    pub unproven: Option<usize>,
    /// The first cut where the unproven text before it reaches [`UNPROVEN_BYTES`]. None
    /// when the sum stays below it through the last checked cut.
    pub past_budget: Option<usize>,
}

/// The check of each cut of one text, run one time for all uses of the text: the colours of
/// an input and its lookalike search share it. Clones share the check. Each use continues
/// the check from where the last use left it.
#[derive(Clone)]
pub struct SharedCheck {
    text: Text,
    chunk_lines: usize,
    relay: Arc<Relay<CheckRun, Chunks>>,
}

/// The chunks of a check at one point: the checked cuts, then the unchecked ones.
struct Chunks {
    checked: Checked,
    /// How many of `checked.starts` are checked.
    kept: usize,
    /// Whether no cut is left to check.
    finished: bool,
}

impl Chunks {
    /// Whether the check has no cut left, or has checked each cut through line `through`.
    fn reached(&self, through: usize) -> bool {
        self.finished
            || self.kept.checked_sub(1).is_none_or(|last| self.checked.starts[last] > through)
    }
}

impl SharedCheck {
    /// The check of `text` cut into chunks of `chunk_lines` lines ([`chunk_starts`]), not
    /// yet run. A clone of a text is O(1).
    #[must_use]
    pub fn new(text: Text, chunk_lines: usize) -> Self {
        Self { text, chunk_lines, relay: Arc::default() }
    }

    #[must_use]
    pub fn text(&self) -> &Text {
        &self.text
    }

    /// The chunks of the text after the check of each cut through its last line
    /// ([`checked_starts`]). Each use gives a grammar of the same language. Slow the first
    /// time: run it off the UI thread.
    #[must_use]
    pub fn get(&self, grammar: &Grammar) -> Checked {
        self.advance(grammar, |chunks| chunks.reached(usize::MAX))
    }

    /// The chunks of the text after the check of each cut through line `through`, or
    /// through the cut where the unproven text reaches [`UNPROVEN_BYTES`]. The cuts after
    /// these stay unchecked.
    #[must_use]
    pub fn get_until(&self, grammar: &Grammar, through: usize) -> Checked {
        self.advance(grammar, |chunks| {
            chunks.reached(through) || chunks.checked.past_budget.is_some()
        })
    }

    /// Check one cut at a time until `done`.
    fn advance(&self, grammar: &Grammar, done: impl Fn(&Chunks) -> bool) -> Checked {
        let create = || CheckRun::new(grammar, chunk_starts(&self.text, self.chunk_lines));
        let step = |run: &mut CheckRun| {
            if !run.reached(usize::MAX) {
                run.step(&self.text);
            }
            run.chunks()
        };
        self.relay.advance(create, step, done).checked.clone()
    }
}

/// A run that several uses step in turn: one use steps it while the others wait. One lock
/// holds the run, whether a use steps it, and the progress after the last step. Thus a use
/// puts back the run and its progress, and wakes each use that waits, in one hold of the
/// lock.
struct Relay<R, P> {
    baton: Mutex<Baton<R, P>>,
    landed: Condvar,
}

impl<R, P> Default for Relay<R, P> {
    fn default() -> Self {
        Self {
            baton: Mutex::new(Baton { run: None, busy: false, progress: None }),
            landed: Condvar::new(),
        }
    }
}

/// The state of a [`Relay`].
struct Baton<R, P> {
    /// The run while no use steps it. None before the first step, and after a step that
    /// panics.
    run: Option<R>,
    /// Whether a use steps the run.
    busy: bool,
    /// The progress after the last step. None before the first step.
    progress: Option<Arc<P>>,
}

/// The value of a lock that a panic left. A step changes the baton only after it ends, so
/// the baton stays as the last step left it.
fn held<T>(lock: LockResult<MutexGuard<'_, T>>) -> MutexGuard<'_, T> {
    lock.unwrap_or_else(PoisonError::into_inner)
}

impl<R, P> Relay<R, P> {
    /// Step the run until `done` accepts its progress, and give that progress. `create`
    /// makes the run when there is none. `step` moves the run one step, when one is left,
    /// and gives the progress after it. While another use steps the run, wait for its step.
    fn advance(
        &self,
        create: impl Fn() -> R,
        step: impl Fn(&mut R) -> P,
        done: impl Fn(&P) -> bool,
    ) -> Arc<P> {
        let mut baton = held(self.baton.lock());
        loop {
            if let Some(progress) = baton.progress.as_ref().filter(|progress| done(progress)) {
                return Arc::clone(progress);
            }
            if baton.busy {
                baton = held(self.landed.wait(baton));
                continue;
            }
            let mut run = baton.run.take().unwrap_or_else(&create);
            baton.busy = true;
            drop(baton);
            let mut stepping = Stepping(Some(self));
            let progress = Arc::new(step(&mut run));
            stepping.0 = None;
            baton = held(self.baton.lock());
            baton.run = Some(run);
            baton.busy = false;
            baton.progress = Some(progress);
            self.landed.notify_all();
        }
    }
}

/// A step of the run of a relay. When the step panics, the run is lost: the relay takes
/// no use as its stepper, and wakes each use that waits. The next use makes a new run.
struct Stepping<'a, R, P>(Option<&'a Relay<R, P>>);

impl<R, P> Drop for Stepping<'_, R, P> {
    fn drop(&mut self) {
        if let Some(relay) = self.0 {
            held(relay.baton.lock()).busy = false;
            relay.landed.notify_all();
        }
    }
}

/// [`clean_starts`], with the first cut that it keeps without proof and the cut where the
/// unproven text reaches [`UNPROVEN_BYTES`].
#[must_use]
pub fn checked_starts(
    grammar: &Grammar,
    text: &Text,
    starts: Vec<usize>,
    through: usize,
) -> Checked {
    let mut run = CheckRun::new(grammar, starts);
    while !run.reached(through) {
        run.step(text);
    }
    run.finish()
}

/// [`checked_starts`], which stops at the cut where the unproven text reaches
/// [`UNPROVEN_BYTES`]. The later cuts stay unchecked.
#[must_use]
pub fn checked_starts_until(
    grammar: &Grammar,
    text: &Text,
    starts: Vec<usize>,
    through: usize,
) -> Checked {
    let mut run = CheckRun::new(grammar, starts);
    while !run.reached(through) && run.past_budget.is_none() {
        run.step(text);
    }
    run.finish()
}

/// A check of the cuts of one text, one cut at a time, from the top ([`clean_starts`]).
struct CheckRun {
    parser: Parser,
    /// The first line of each chunk before the check.
    starts: Vec<usize>,
    /// The first line of each checked chunk.
    kept: Vec<usize>,
    /// The index in `starts` of the next cut to check.
    next: usize,
    /// The clean line where the next parse starts.
    from: usize,
    /// The joins in a row with no clean line after them.
    stalled: usize,
    /// The unproven cuts in a row.
    unproven_run: usize,
    /// Whether the last parse has an error.
    broken: bool,
    /// The bytes of unproven text before the next cut.
    unproven_bytes: usize,
    unproven: Option<usize>,
    past_budget: Option<usize>,
}

impl CheckRun {
    fn new(grammar: &Grammar, starts: Vec<usize>) -> Self {
        let first = starts.first().copied();
        Self {
            parser: parser(grammar),
            kept: Vec::from_iter(first),
            next: 1,
            from: first.unwrap_or_default(),
            stalled: 0,
            unproven_run: 0,
            broken: false,
            unproven_bytes: 0,
            unproven: None,
            past_budget: None,
            starts,
        }
    }

    /// Whether the check has no cut left, or has checked each cut through line `through`.
    fn reached(&self, through: usize) -> bool {
        self.next >= self.starts.len() || self.kept.last().is_none_or(|&start| start > through)
    }

    /// Check the next cut.
    fn step(&mut self, text: &Text) {
        let cut = self.starts[self.next];
        let (verdict, unproven_text) = if self.stalled == CHECK_CHUNKS {
            (Verdict::Unproven, false)
        } else {
            let most = if self.unproven_run < UNPROVEN_RUN { CHECK_CHUNKS } else { PAIR_CHUNKS };
            let cuts = &self.starts[self.next..];
            let check = joined_cuts(&mut self.parser, text, self.from, cuts, most, self.broken);
            self.broken = check.broken;
            (check.verdict, check.unproven_text)
        };
        if unproven_text {
            self.unproven_bytes += text.span(self.from..cut).len();
            if self.unproven_bytes >= UNPROVEN_BYTES {
                self.past_budget.get_or_insert(cut);
            }
        }
        match verdict {
            Verdict::Joins { cuts, resume } => {
                self.next += cuts;
                self.unproven_run = 0;
                match resume {
                    Some(line) => {
                        self.from = line;
                        self.stalled = 0;
                    }
                    None => self.stalled += 1,
                }
                return;
            }
            Verdict::Unproven => {
                self.unproven.get_or_insert(cut);
                self.unproven_run += 1;
            }
            Verdict::Stays => self.unproven_run = 0,
        }
        self.kept.push(cut);
        self.from = cut;
        self.next += 1;
        self.stalled = 0;
    }

    /// The chunks so far: the checked cuts, then the unchecked ones.
    fn chunks(&self) -> Chunks {
        let rest = self.starts.get(self.next..).unwrap_or_default();
        let mut starts = Vec::with_capacity(self.kept.len() + rest.len());
        starts.extend_from_slice(&self.kept);
        starts.extend_from_slice(rest);
        let checked = Checked { starts, unproven: self.unproven, past_budget: self.past_budget };
        Chunks { checked, kept: self.kept.len(), finished: rest.is_empty() }
    }

    fn finish(mut self) -> Checked {
        if let Some(rest) = self.starts.get(self.next..) {
            self.kept.extend_from_slice(rest);
        }
        Checked { starts: self.kept, unproven: self.unproven, past_budget: self.past_budget }
    }
}

/// What a check decides of the next cut.
#[derive(Debug)]
enum Verdict {
    /// The cut falls outside each node.
    Stays,
    /// The cut stays, but a node can cross it.
    Unproven,
    /// The cut goes, with the cuts after it that the same nodes cross.
    Joins {
        /// How many cuts join, from the first. Each node across the first cut holds it,
        /// so the cuts it crosses come in a row from the first.
        cuts: usize,
        /// A clean line after the nodes that cross the cuts, before the next cut that
        /// stays.
        resume: Option<usize>,
    },
}

/// A check of one cut: its verdict, and whether the parse that decided it has an error. A
/// chunk after one with an error is likely to have one too.
struct Check {
    verdict: Verdict,
    broken: bool,
    /// The cut stays, and the chunk before it has a parse error of its own, or the cut
    /// stays without proof.
    unproven_text: bool,
}

/// Whether a top-level node crosses byte `end` of its source.
fn crosses(node: &tree_sitter::Node, end: usize) -> bool {
    node.start_byte() < end && end < node.end_byte()
}

/// The cuts among `cuts` that a node crosses in the parse from `from`, a clean line, as
/// [`clean_starts`] decides them, in spans of `most` chunks at most. `broken` tells that the
/// last check had an error: the span of two chunks then parses first, and the chunk alone
/// parses only when a node crosses the cut.
fn joined_cuts(
    parser: &mut Parser,
    text: &Text,
    from: usize,
    cuts: &[usize],
    most: usize,
    broken: bool,
) -> Check {
    let count = text.line_count();
    let source = |chunks: usize| text.span(from..cuts.get(chunks - 1).copied().unwrap_or(count));
    let byte = |line: usize| text.span(from..line).len();
    let end = byte(cuts[0]);
    let unproven = Check { verdict: Verdict::Unproven, broken: true, unproven_text: true };
    let mut pair = None;
    if broken {
        let Some(tree) = parser.parse(source(PAIR_CHUNKS), None) else {
            return unproven;
        };
        let root = tree.root_node();
        let mut cursor = tree.walk();
        let children: Vec<_> = root.children(&mut cursor).collect();
        if !children.iter().any(|node| crosses(node, end)) {
            let unproven_text =
                children.iter().any(|node| node.end_byte() <= end && node.has_error());
            return Check { verdict: Verdict::Stays, broken: root.has_error(), unproven_text };
        }
        drop(children);
        drop(cursor);
        pair = Some(tree);
    }
    match parser.parse(source(1), None) {
        None => return unproven,
        Some(tree) if !tree.root_node().has_error() => {
            return Check { verdict: Verdict::Stays, broken: false, unproven_text: false };
        }
        Some(_) => {}
    }
    for chunks in PAIR_CHUNKS..=most.min(cuts.len() + 1) {
        let source = source(chunks);
        let Some(tree) = pair.take().or_else(|| parser.parse(source, None)) else {
            return unproven;
        };
        let broken = tree.root_node().has_error();
        let mut cursor = tree.walk();
        let children: Vec<_> = tree.root_node().children(&mut cursor).collect();
        let across: Vec<_> = children.iter().filter(|node| crosses(node, end)).collect();
        if across.is_empty() {
            return Check { verdict: Verdict::Stays, broken, unproven_text: true };
        }
        if across.iter().any(|node| node.has_error()) {
            continue;
        }
        let crossed = |cut: usize| across.iter().any(|node| crosses(node, byte(cut)));
        let joined = cuts[..chunks - 1].iter().take_while(|&&cut| crossed(cut)).count();
        let after = across.iter().map(|node| node.end_byte()).max().unwrap_or(end);
        let next = cuts.get(joined).map_or(source.len(), |&cut| byte(cut));
        let first_error = children
            .iter()
            .filter(|node| node.end_byte() > after && node.has_error())
            .map(tree_sitter::Node::start_byte)
            .min()
            .unwrap_or(source.len());
        // A node with an error starts clean: only its own bytes are broken.
        let resume = clean_line(source, &children, after..next.min(first_error + 1))
            .map(|start| from + source[..start].bytes().filter(|&b| b == b'\n').count());
        return Check {
            verdict: Verdict::Joins { cuts: joined, resume },
            broken,
            unproven_text: false,
        };
    }
    unproven
}

/// The start of the last line of `source` in `bytes` that lies outside each of `children`,
/// the top-level nodes in order.
fn clean_line(source: &str, children: &[tree_sitter::Node], bytes: Range<usize>) -> Option<usize> {
    let inside = |byte: usize| {
        let before = children.partition_point(|node| node.start_byte() < byte);
        before > 0 && byte < children[before - 1].end_byte()
    };
    let head = &source.as_bytes()[..bytes.end];
    let starts = head.iter().enumerate().rev().filter(|&(_, &b)| b == b'\n').map(|(at, _)| at + 1);
    starts
        .take_while(|&start| start >= bytes.start)
        .find(|&start| start < bytes.end && !inside(start))
}

/// The first line of each chunk of `text`, `chunk_lines` lines or a little more each, as
/// [`highlight`] cuts them.
#[must_use]
pub fn chunk_starts(text: &Text, chunk_lines: usize) -> Vec<usize> {
    let count = text.line_count();
    cut(0..count, chunk_lines, (1..count).map(|n| top_level(text, n)))
}

/// The first line of each chunk of lines `lines`, `chunk_lines` lines or a little more each.
/// `tops` says, for each line after the first in order, whether it starts an item at the top
/// level ([`top_level_line`]).
#[must_use]
pub fn cut(
    lines: Range<usize>,
    chunk_lines: usize,
    tops: impl IntoIterator<Item = bool>,
) -> Vec<usize> {
    let mut cut = Cut::new(lines, chunk_lines);
    tops.into_iter().for_each(|top| cut.line(top));
    cut.finish()
}

/// [`cut`] one line at a time: each chunk ends before the first top-level line at or after
/// its `chunk_lines`th line, within another `chunk_lines` lines; without one, at its
/// `chunk_lines`th line.
#[derive(Debug)]
pub struct Cut {
    end: usize,
    size: usize,
    /// The line [`Cut::line`] gives next.
    next: usize,
    /// Where the chunk being read starts.
    start: usize,
    starts: Vec<usize>,
}

impl Cut {
    #[must_use]
    pub fn new(lines: Range<usize>, chunk_lines: usize) -> Self {
        let size = chunk_lines.max(1);
        let mut starts = Vec::with_capacity(lines.len().div_ceil(size));
        if !lines.is_empty() {
            starts.push(lines.start);
        }
        Self { end: lines.end, size, next: lines.start + 1, start: lines.start, starts }
    }

    /// The next line, after the first, starts an item at the top level or not.
    pub fn line(&mut self, top: bool) {
        let n = self.next;
        self.next += 1;
        let want = self.start + self.size;
        if n >= self.end || n < want {
            return;
        }
        if n == want + self.size {
            // No top-level line in the chunk's window: it ends at its `size`th line, and
            // the next chunk's window starts here.
            self.start = want;
            self.starts.push(want);
        }
        if top {
            self.start = n;
            self.starts.push(n);
        }
    }

    /// The chunks' first lines.
    #[must_use]
    pub fn finish(mut self) -> Vec<usize> {
        let want = self.start + self.size;
        if !self.starts.is_empty() && want < self.end {
            // The window ran to the end without a top-level line.
            self.starts.push(want);
        }
        self.starts
    }
}

/// The spans of lines `lines` of `text`, parsed alone; line 0 of the result is
/// `lines.start`. Lines past the end of `text` have none.
#[must_use]
pub fn highlight_lines(grammar: &Grammar, text: &Text, lines: Range<usize>) -> LineSpans {
    let count = text.line_count();
    let lines = lines.start.min(count)..lines.end.min(count);
    highlight_source(grammar, text.span(lines))
}

/// The spans of each line of `source`, parsed alone. Lines end at `\n`.
#[must_use]
pub fn highlight_source(grammar: &Grammar, source: &str) -> LineSpans {
    let mut parser = parser(grammar);
    let mut spans = LineSpans::default();
    highlight_chunk(grammar, &mut parser, source, &mut spans);
    spans
}

#[expect(
    clippy::expect_used,
    reason = "invariant: `Grammar::new` checked the language's ABI against this tree-sitter"
)]
fn parser(grammar: &Grammar) -> Parser {
    let mut parser = Parser::new();
    parser.set_language(&grammar.language).expect("Grammar::new loaded the language into a parser");
    parser
}

/// Where the chunk of `text` from line `start` ends, as [`chunk_end_by`] finds it.
#[cfg(test)]
fn chunk_end(text: &Text, start: usize, lines: usize) -> usize {
    chunk_end_by(text.line_count(), start, lines, |n| top_level(text, n))
}

/// Where the chunk from line `start` ends, in lines that end at `count`: the first
/// top-level line at or after `start + lines`, within another `lines` lines; else
/// `start + lines`. The rule [`Cut`] follows a line at a time.
#[cfg(test)]
fn chunk_end_by(
    count: usize,
    start: usize,
    lines: usize,
    top_level: impl Fn(usize) -> bool,
) -> usize {
    let want = start + lines;
    if want >= count {
        return count;
    }
    (want..count.min(want + lines)).find(|&n| top_level(n)).unwrap_or(want)
}

/// Whether a line whose first characters are `first` and `second` starts an item: it starts
/// at column 0 and does not close a block (`}`, `)`, `]`) or an element (`</`).
#[must_use]
pub fn starts_item(first: Option<char>, second: Option<char>) -> bool {
    match (first, second) {
        (None | Some('}' | ')' | ']'), _) | (Some('<'), Some('/')) => false,
        (Some(first), _) => !first.is_whitespace(),
    }
}

/// Whether a line that starts with `head` starts an item at the top level: it starts an item
/// ([`starts_item`]) and follows a blank line.
#[must_use]
pub fn top_level_line(head: &str, after_blank: bool) -> bool {
    let mut chars = head.chars();
    starts_item(chars.next(), chars.next()) && after_blank
}

/// Line `n` of `text` starts an item at the top level; `n` is past the first line.
pub(crate) fn top_level(text: &Text, n: usize) -> bool {
    top_level_line(text.line(n), text.line(n - 1).trim().is_empty())
}

/// The language pattern `pattern` names, if any, and whether it combines its matches.
fn injected_language(query: &Query, pattern: usize) -> (Option<&str>, bool) {
    let settings = query.property_settings(pattern);
    let combined = settings.iter().any(|setting| &*setting.key == COMBINED);
    let name = settings.iter().find(|setting| &*setting.key == LANGUAGE);
    (name.and_then(|setting| setting.value.as_deref()), combined)
}

/// The language name a match captures in the text: trimmed, at most [`MAX_LANGUAGE_BYTES`]
/// before trimming, and not empty.
fn captured_language<'s>(
    injections: &Injections,
    found: &tree_sitter::QueryMatch<'_, '_>,
    source: &'s [u8],
) -> Option<&'s str> {
    let index = injections.language?;
    let capture = found.captures().iter().find(|capture| capture.index == index)?;
    let bytes = source.get(capture.node.byte_range())?;
    if bytes.len() > MAX_LANGUAGE_BYTES {
        return None;
    }
    let name = std::str::from_utf8(bytes).ok()?.trim();
    (!name.is_empty()).then_some(name)
}

/// Whether an injection of `language` parses `range`: inline Markdown only where it holds a
/// byte that can start markup.
fn includes(language: &str, range: &tree_sitter::Range, source: &[u8]) -> bool {
    language != MARKDOWN_INLINE
        || source
            .get(range.start_byte..range.end_byte)
            .is_some_and(|bytes| bytes.iter().any(|byte| MARKDOWN_INLINE_TRIGGERS.contains(byte)))
}

/// The ranges a combined injection of `language` parses, from its matches' sorted ranges.
/// Inline Markdown keeps the bytes between two ranges, so markup cannot join across them.
fn joined_ranges(language: &str, ranges: Vec<tree_sitter::Range>) -> Vec<tree_sitter::Range> {
    if language != MARKDOWN_INLINE {
        return ranges;
    }
    let mut joined: Vec<tree_sitter::Range> = Vec::with_capacity(2 * ranges.len());
    for range in ranges {
        if let Some(last) = joined.last().copied()
            && last.end_byte < range.start_byte
        {
            joined.push(tree_sitter::Range {
                start_byte: last.end_byte,
                end_byte: range.start_byte,
                start_point: last.end_point,
                end_point: range.start_point,
            });
        }
        joined.push(range);
    }
    joined
}

/// Whether a capture may start inside the one before it in an injected parse.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Nesting {
    /// The text's own parse: every capture counts.
    All,
    /// An injected parse: a capture inside the previous one is skipped.
    Outermost,
}

/// The captures of `query` under `node`, in match order, as (bytes, capture), each capture
/// index raised by `first`. A capture an earlier match gave the same bytes counts once,
/// however many matches lie between: a pattern with several captures under one node matches
/// once per combination of them.
fn captures(
    query: &Query,
    node: Node<'_>,
    source: &[u8],
    (nesting, first): (Nesting, u16),
    items: &mut Vec<(Range<usize>, u16)>,
) {
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, node, source);
    let mut last = 0..0;
    let mut seen = HashSet::new();
    while let Some(found) = matches.next() {
        let overlap = query
            .property_settings(found.pattern_index)
            .iter()
            .any(|setting| &*setting.key == ALLOW_OVERLAP);
        for capture in found.captures() {
            let range = capture.node.byte_range();
            let skip = match nesting {
                Nesting::All => range == last,
                Nesting::Outermost => !overlap && range.start < last.end,
            };
            if skip || !seen.insert((range.clone(), capture.index)) {
                continue;
            }
            // Fewer than `NO_CAPTURE` captures in all, as `Grammar::inject` checks.
            let index = u16::try_from(capture.index)
                .ok()
                .and_then(|index| index.checked_add(first))
                .unwrap_or(NO_CAPTURE);
            items.push((range.clone(), index));
            if nesting == Nesting::All || !overlap {
                last = range;
            }
        }
    }
}

/// The captures of the injections in `tree` of the languages `grammar` has a grammar for,
/// each parsed alone.
fn injected(
    grammar: &Grammar,
    parser: &mut Parser,
    tree: &tree_sitter::Tree,
    source: &[u8],
    items: &mut Vec<(Range<usize>, u16)>,
) {
    let Some(injections) = &grammar.injections else {
        return;
    };
    let mut layers = Vec::new();
    // Each combined language's ranges, in the order the language first matches.
    let mut combined_layers: Vec<(&str, &Grammar, u16, Vec<tree_sitter::Range>)> = Vec::new();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&injections.query, tree.root_node(), source);
    while let Some(found) = matches.next() {
        let (named, combines) = injected_language(&injections.query, found.pattern_index);
        let Some((name, injecting, first)) = named
            .or_else(|| captured_language(injections, found, source))
            .and_then(|name| grammar.resolve(name))
        else {
            continue;
        };
        let mut ranges: Vec<_> = found
            .captures()
            .iter()
            .filter(|capture| capture.index == injections.content)
            .map(|capture| capture.node.range())
            .filter(|range| includes(name, range, source))
            .collect();
        if ranges.is_empty() {
            continue;
        }
        if combines {
            match combined_layers.iter_mut().find(|(known, ..)| *known == name) {
                Some((.., all)) => all.append(&mut ranges),
                None => combined_layers.push((name, injecting, first, ranges)),
            }
        } else {
            ranges.sort_by_key(|range| (range.start_byte, range.end_byte));
            layers.push(((injecting, first), ranges));
        }
    }
    for (name, injecting, first, mut ranges) in combined_layers {
        ranges.sort_by_key(|range| (range.start_byte, range.end_byte));
        layers.push(((injecting, first), joined_ranges(name, ranges)));
    }
    // As the editors order their layers. Stable, so layers that start together keep theirs.
    layers.sort_by_key(|(_, ranges)| ranges.first().map(|range| range.start_byte));
    for ((injecting, first), ranges) in layers {
        if let Err(error) = parser.set_language(&injecting.language) {
            tracing::warn!(%error, name = &*injecting.name, "an injected grammar does not load; it shows plain");
            continue;
        }
        if let Err(error) = parser.set_included_ranges(&ranges) {
            tracing::warn!(%error, "an injection's ranges are out of order; it shows plain");
            continue;
        }
        if let Some(layer) = parser.parse(source, None) {
            captures(
                &injecting.query,
                layer.root_node(),
                source,
                (Nesting::Outermost, first),
                items,
            );
        }
    }
    if let Err(error) = parser.set_included_ranges(&[]) {
        // An empty list is the whole text, which tree-sitter always takes.
        tracing::error!(%error, "the parser keeps an injection's ranges");
    }
    if let Err(error) = parser.set_language(&grammar.language) {
        // `Grammar::new` loaded this language, so the linked tree-sitter takes it.
        tracing::error!(%error, "the parser keeps an injected grammar");
    }
}

/// Push each capture onto the stacks of its bytes, in order of where it starts.
fn paint_items(paint: &mut [[u16; CAPTURE_DEPTH]], mut items: Vec<(Range<usize>, u16)>) {
    // Stable, so captures that start together keep their order.
    items.sort_by_key(|(range, _)| range.start);
    for (range, capture) in items {
        paint[range].iter_mut().for_each(|stack| push(stack, capture));
    }
}

/// Push the spans of each line of `text` onto `spans`.
fn highlight_chunk(grammar: &Grammar, parser: &mut Parser, text: &str, spans: &mut LineSpans) {
    let source = text.as_bytes();
    let mut paint = vec![NO_CAPTURES; source.len()];
    if let Some(tree) = parser.parse(source, None) {
        let mut items = Vec::new();
        captures(&grammar.query, tree.root_node(), source, (Nesting::All, 0), &mut items);
        injected(grammar, parser, &tree, source, &mut items);
        paint_items(&mut paint, items);
    } else {
        tracing::warn!("the parser gave no tree; the lines show plain");
    }
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']).len();
        push_runs(&paint[at..at + body], spans);
        spans.end_line();
        at += line.len();
    }
}

/// The runs of one capture stack in a line's paint. A line too long for a `u32` offset gets
/// none.
fn push_runs(paint: &[[u16; CAPTURE_DEPTH]], spans: &mut LineSpans) {
    if u32::try_from(paint.len()).is_err() {
        return;
    }
    let mut start = 0;
    for run in paint.chunk_by(|a, b| a == b) {
        let end = start + run.len();
        if run[0] != NO_CAPTURES {
            spans.spans.push(Span {
                start: u32::try_from(start).unwrap_or(u32::MAX),
                end: u32::try_from(end).unwrap_or(u32::MAX),
                stack: run[0],
            });
        }
        start = end;
    }
}

#[cfg(test)]
mod tests {
    use merge_core::testing::text;
    use std::sync::Arc;

    use super::*;

    fn rust() -> Grammar {
        Grammar::new(
            tree_sitter_rust::LANGUAGE.into(),
            RUST,
            tree_sitter_rust::HIGHLIGHTS_QUERY,
            tree_sitter_rust::INJECTIONS_QUERY,
        )
        .expect("the Rust queries compile")
    }

    const RUST: &str = "rust";

    /// Line `n`'s spans as (range, innermost capture name).
    fn named<'g>(
        grammar: &'g Grammar,
        spans: &LineSpans,
        n: usize,
    ) -> Vec<(Range<usize>, &'g str)> {
        stacks(grammar, spans, n)
            .into_iter()
            .map(|(range, names)| (range, *names.last().expect("a span has a capture")))
            .collect()
    }

    /// Line `n`'s spans as (range, capture names outermost first).
    fn stacks<'g>(
        grammar: &'g Grammar,
        spans: &LineSpans,
        n: usize,
    ) -> Vec<(Range<usize>, Vec<&'g str>)> {
        spans
            .line(n)
            .iter()
            .map(|span| {
                let names = span
                    .captures()
                    .map(|c| grammar.capture_name(c).expect("a span names the grammar's captures"));
                (span.range(), names.collect())
            })
            .collect()
    }

    /// The host of the injection tests: Rust, which injects `inner` into string contents.
    fn host(injections: &str) -> Grammar {
        Grammar::new(
            tree_sitter_rust::LANGUAGE.into(),
            RUST,
            "(string_literal) @string",
            injections,
        )
        .expect("the host queries compile")
    }

    const INNER: &str = "inner";
    const INJECT_INNER: &str =
        "((string_content) @injection.content (#set! injection.language \"inner\"))";

    /// `inner`: Rust under another name, which captures only identifiers.
    fn inner() -> Arc<Grammar> {
        let grammar =
            Grammar::new(tree_sitter_rust::LANGUAGE.into(), INNER, "(identifier) @inner.name", "")
                .expect("the inner query compiles");
        Arc::new(grammar)
    }

    #[test]
    fn a_function_takes_the_querys_captures() {
        let grammar = rust();
        let spans = highlight(&grammar, &text("fn a() {}\n"), CHUNK_LINES);
        assert_eq!(
            named(&grammar, &spans, 0),
            [
                (0..2, "keyword"),
                (3..4, "function"),
                (4..6, "punctuation.bracket"),
                (7..9, "punctuation.bracket"),
            ]
        );
    }

    #[test]
    fn spans_are_in_bytes_of_their_line_without_the_terminator() {
        let grammar = rust();
        let spans = highlight(&grammar, &text("// a\r\nlet s = \"x\";\r\n"), CHUNK_LINES);
        assert_eq!(named(&grammar, &spans, 0), [(0..4, "comment")]);
        let second = named(&grammar, &spans, 1);
        assert!(second.contains(&(0..3, "keyword")), "{second:?}");
        assert!(second.contains(&(8..11, "string")), "{second:?}");
        assert_eq!(second.last().map(|(range, _)| range.end), Some(12), "{second:?}");
    }

    #[test]
    fn a_comment_across_lines_covers_each() {
        let grammar = rust();
        let spans = highlight(&grammar, &text("/* a\nbc */\n"), CHUNK_LINES);
        assert_eq!(named(&grammar, &spans, 0), [(0..4, "comment")]);
        assert_eq!(named(&grammar, &spans, 1), [(0..5, "comment")]);
    }

    #[test]
    fn blank_lines_and_lines_past_the_end_have_none() {
        let grammar = rust();
        let spans = highlight(&grammar, &text("fn a() {}\n\nfn b() {}\n"), CHUNK_LINES);
        assert_eq!(spans.line(1), []);
        assert_eq!(spans.line(3), []);
        assert_eq!(highlight(&grammar, &text(""), CHUNK_LINES), LineSpans::default());
    }

    const ITEMS: &str = "\
fn a() {
    let x = 1;
}

/// Doc.
fn b() -> u8 {

    2
}

struct C;
";

    #[test]
    fn chunks_cut_before_top_level_lines_and_match_one_parse() {
        let grammar = rust();
        let text = text(ITEMS);
        let whole = highlight(&grammar, &text, CHUNK_LINES);
        // Four-line chunks look at lines 4..8, then 8..11. They cut before `/// Doc.` (line
        // 4) and `struct C;` (line 10). The blank line 6 inside `b` comes before the window
        // and is followed by an indented line; line 8 is a closing brace.
        assert_eq!(chunk_end(&text, 0, 4), 4);
        assert_eq!(chunk_end(&text, 4, 4), 10);
        assert_eq!(chunk_end(&text, 10, 4), 11);
        assert_eq!(highlight(&grammar, &text, 4), whole);
    }

    #[test]
    fn the_chunks_start_where_each_one_before_ends() {
        // The cuts of the test above: 0..4, 4..10, 10..11.
        assert_eq!(chunk_starts(&text(ITEMS), 4), [0, 4, 10]);
        // No top-level line: cuts every two lines.
        assert_eq!(chunk_starts(&text("a\nb\nc\nd\ne\nf\n"), 2), [0, 2, 4]);
        assert_eq!(chunk_starts(&text("a\n"), CHUNK_LINES), [0]);
        assert_eq!(chunk_starts(&text(""), CHUNK_LINES), [0; 0]);
        // A chunk of no lines would never end; it takes one.
        assert_eq!(chunk_starts(&text("a\nb\n"), 0), [0, 1]);
    }

    #[test]
    fn each_chunk_parsed_alone_gives_the_lines_of_the_whole_parse() {
        let grammar = rust();
        let text = text(ITEMS);
        let whole = highlight(&grammar, &text, CHUNK_LINES);
        let starts = chunk_starts(&text, 4);
        let ends = starts.iter().skip(1).copied().chain([text.line_count()]);
        for (start, end) in starts.iter().copied().zip(ends) {
            let chunk = highlight_lines(&grammar, &text, start..end);
            for n in start..end {
                assert_eq!(chunk.line(n - start), whole.line(n), "line {n}");
            }
            assert_eq!(chunk.line(end - start), [], "a chunk holds only its own lines");
        }
        // `fn` of `fn b` on line 5 of the text is line 1 of its chunk, at bytes 0..2.
        let chunk = highlight_lines(&grammar, &text, 4..10);
        assert_eq!(named(&grammar, &chunk, 1).first(), Some(&(0..2, "keyword")));
    }

    /// A block comment over lines 2..6. Line 4 starts at column 0 after a blank line, so
    /// four-line chunks cut before it, inside the comment.
    const CROSSING: &str = "fn a() {}\n\n/* one\n\ntwo - three\n*/\nfn b() {}\n";

    fn bash() -> Grammar {
        Grammar::new(
            tree_sitter_bash::LANGUAGE.into(),
            "bash",
            "(comment) @comment (string) @string",
            "",
        )
        .expect("the query compiles")
    }

    #[test]
    fn a_cut_inside_a_comment_goes() {
        let grammar = rust();
        let text = text(CROSSING);
        assert_eq!(chunk_starts(&text, 4), [0, 4]);
        assert_eq!(clean_starts(&grammar, &text, vec![0, 4], usize::MAX), [0]);
        let whole = highlight(&grammar, &text, CHUNK_LINES);
        assert_eq!(named(&grammar, &whole, 4), [(0..11, "comment")]);
        assert_eq!(highlight(&grammar, &text, 4), whole);
    }

    #[test]
    fn a_cut_inside_a_string_goes_when_the_chunk_after_parses_clean() {
        // A string over lines 0..5, then a comment. Three-line chunks cut before line 3,
        // and lines 3..6 alone parse clean: the `"` on line 4 opens a string that the `"` in
        // the comment closes.
        let grammar = bash();
        let text = text("echo \"a\nb\n\nx - y\n\"\n# \"\necho b\n");
        assert_eq!(chunk_starts(&text, 3), [0, 3, 6]);
        assert_eq!(clean_starts(&grammar, &text, vec![0, 3, 6], usize::MAX), [0, 6]);
        let whole = highlight(&grammar, &text, CHUNK_LINES);
        assert_eq!(named(&grammar, &whole, 5), [(0..3, "comment")]);
        assert_eq!(highlight(&grammar, &text, 3), whole);
    }

    #[test]
    fn a_string_that_closes_after_a_cut_leaves_the_next_chunk_code() {
        // A string from line 1 closes on line 4, after the cut at line 3. The chunk from
        // line 6 is code: a parse from line 3 would read the closing `"` as an opening one.
        let grammar = bash();
        let text = text("echo a\necho \"b\n\nc\n\"\n\necho \"d\" e\nf\n");
        assert_eq!(chunk_starts(&text, 3), [0, 3, 6]);
        assert_eq!(clean_starts(&grammar, &text, vec![0, 3, 6], usize::MAX), [0, 6]);
        assert_eq!(highlight(&grammar, &text, 3), highlight(&grammar, &text, CHUNK_LINES));
    }

    #[test]
    fn a_cut_after_a_chunk_with_its_own_error_stays() {
        // `fn a(` never closes, in the chunk or past the cut: the error is the code's.
        let grammar = rust();
        let text = text("fn a( {\n\nfn b() {}\n\nfn c() {}\n");
        assert_eq!(clean_starts(&grammar, &text, vec![0, 2, 4], usize::MAX), [0, 2, 4]);
    }

    #[test]
    fn a_chunk_that_parses_clean_alone_keeps_its_cut_after_a_chunk_with_an_error() {
        // `fn a(` takes the next lines into an error, so the cut at 1 stays without proof.
        // Line 1 alone parses clean, so the cut at 2 stays, though `else` continues the `if`.
        let grammar = rust();
        let text = text("fn a( {\nif x { a(); }\nelse { b(); }\n");
        let checked = checked_starts(&grammar, &text, vec![0, 1, 2], usize::MAX);
        assert_eq!(
            checked,
            Checked { starts: vec![0, 1, 2], unproven: Some(1), past_budget: None }
        );
    }

    /// Six lines that do not parse: each starts with a number. One error node holds the
    /// numbers, and each function after a number parses. Then a comment over lines 6..12.
    const BROKEN_THEN_COMMENT: &str = concat!(
        "      0  fn f() {}\n      1  fn f() {}\n      2  fn f() {}\n",
        "      3  fn f() {}\n      4  fn f() {}\n      5  fn f() {}\n",
        "/* one\n\ntwo\n\nthree\n*/\nfn b() {}\n",
    );

    #[test]
    fn after_unproven_cuts_in_a_row_a_span_takes_two_chunks_at_most() {
        // The error node crosses the cuts at 2 and 4. Lines 4..10 end inside the comment,
        // so only a span of three chunks proves the cut at 8 inside it.
        let grammar = rust();
        let text = text(BROKEN_THEN_COMMENT);
        let checked = checked_starts(&grammar, &text, vec![0, 2, 4, 8, 10], 4);
        assert_eq!(
            checked,
            Checked { starts: vec![0, 2, 4, 8, 10], unproven: Some(2), past_budget: None }
        );
    }

    #[test]
    fn a_proven_cut_ends_the_run_of_unproven_cuts() {
        // The cut at 6 falls after the error node and stays with proof. Then a span of three
        // chunks proves the comment across the cuts at 8 and 10.
        let grammar = rust();
        let text = text(BROKEN_THEN_COMMENT);
        let checked = checked_starts(&grammar, &text, vec![0, 2, 4, 6, 8, 10], usize::MAX);
        assert_eq!(
            checked,
            Checked { starts: vec![0, 2, 4, 6], unproven: Some(2), past_budget: None }
        );
    }

    /// A chunk of two lines: a line that does not parse, as it starts with a number, then a
    /// comment. The chunk holds a third of [`UNPROVEN_BYTES`] and 100 bytes more, so three
    /// such chunks reach it and two do not.
    fn broken_chunk() -> String {
        let line = "      0  fn f() {}\n// ";
        let comment = UNPROVEN_BYTES / 3 + 100 - line.len() - 1;
        format!("{line}{}\n", "x".repeat(comment))
    }

    /// A chunk of two lines, the size of [`broken_chunk`], that parses clean.
    fn clean_chunk() -> String {
        let line = "fn a() {}\n// ";
        let comment = broken_chunk().len() - line.len() - 1;
        format!("{line}{}\n", "x".repeat(comment))
    }

    #[test]
    fn the_unproven_text_reaches_the_budget_at_the_cut_after_it() {
        // Chunks of two lines. The third broken chunk ends at the cut at 6.
        let grammar = rust();
        let text = text(&broken_chunk().repeat(5));
        let checked = checked_starts(&grammar, &text, vec![0, 2, 4, 6, 8], usize::MAX);
        assert_eq!(checked.starts, [0, 2, 4, 6, 8]);
        assert_eq!(checked.past_budget, Some(6));
    }

    #[test]
    fn chunks_that_parse_clean_add_nothing_to_the_unproven_text() {
        // Broken chunks at 0, 4 and 8, clean chunks at 2 and 6. The third broken chunk
        // ends at the cut at 10.
        let grammar = rust();
        let source = [broken_chunk(), clean_chunk()].concat().repeat(3);
        let checked =
            checked_starts(&grammar, &text(&source), (0..12).step_by(2).collect(), usize::MAX);
        assert_eq!(checked.past_budget, Some(10));
    }

    #[test]
    fn a_join_adds_nothing_to_the_unproven_text() {
        // A comment over lines 0..3, larger than the budget, crosses the cut at 2 and
        // closes before line 3. The join proves it.
        let grammar = rust();
        let source = format!("/*\n{}\n*/\nfn a() {{}}\nfn b() {{}}\n", "x".repeat(UNPROVEN_BYTES));
        let checked = checked_starts(&grammar, &text(&source), vec![0, 2, 4], usize::MAX);
        assert_eq!(checked, Checked { starts: vec![0, 4], unproven: None, past_budget: None });
    }

    #[test]
    fn an_unproven_cut_adds_its_chunk_to_the_unproven_text() {
        // An open string, then eleven lines of a tenth of the budget each. Each chunk of
        // two lines has an error of its own up to the cut at 10. The cut at 12 stays without
        // proof, and its chunk takes the sum from nine tenths of the budget past it.
        let grammar = rust();
        let line = format!("{}\n", "x".repeat(UNPROVEN_BYTES / 10));
        let source = format!("const S: &str = \"\n{}\";\nfn a() {{}}\n", line.repeat(11));
        let starts = vec![0, 2, 4, 6, 8, 10, 12];
        let checked = checked_starts(&grammar, &text(&source), starts, usize::MAX);
        assert_eq!(checked.unproven, Some(12));
        assert_eq!(checked.past_budget, Some(12));
    }

    /// Five broken chunks of two lines, then a comment over lines 10..13 across the cut at
    /// 12.
    fn broken_then_comment() -> String {
        format!("{}/*\n\n*/\nfn a() {{}}\n", broken_chunk().repeat(5))
    }

    #[test]
    fn the_full_check_continues_past_the_budget() {
        let grammar = rust();
        let checked = checked_starts(
            &grammar,
            &text(&broken_then_comment()),
            vec![0, 2, 4, 6, 8, 10, 12],
            usize::MAX,
        );
        assert_eq!(checked.starts, [0, 2, 4, 6, 8, 10]);
        assert_eq!(checked.past_budget, Some(6));
    }

    #[test]
    fn the_check_until_the_budget_leaves_the_later_cuts_unchecked() {
        let grammar = rust();
        let starts = vec![0, 2, 4, 6, 8, 10, 12];
        let checked =
            checked_starts_until(&grammar, &text(&broken_then_comment()), starts, usize::MAX);
        assert_eq!(checked.starts, [0, 2, 4, 6, 8, 10, 12]);
        assert_eq!(checked.past_budget, Some(6));
    }

    #[test]
    fn a_shared_check_continues_from_where_the_search_left_it() {
        // Chunks of two lines: `chunk_starts` cuts at each line after a blank one, and
        // without one at the second line.
        let grammar = rust();
        let check = SharedCheck::new(text(&broken_then_comment()), 2);
        let all = vec![0, 2, 4, 6, 8, 10, 12];
        assert_eq!(chunk_starts(check.text(), 2), all);
        assert_eq!(check.get_until(&grammar, usize::MAX).starts, all);
        let checked = check.get(&grammar);
        assert_eq!(checked.starts, [0, 2, 4, 6, 8, 10]);
        assert_eq!(checked.past_budget, Some(6));
        assert_eq!(check.get_until(&grammar, usize::MAX).starts, [0, 2, 4, 6, 8, 10]);
    }

    /// A step of a relay that counts its steps.
    fn count(run: &mut u32) -> u32 {
        *run += 1;
        *run
    }

    #[test]
    fn a_use_that_waits_for_a_step_wakes_when_the_step_ends() {
        use std::sync::{Barrier, mpsc};
        let relay = Relay::<u32, u32>::default();
        assert_eq!(*relay.advance(|| 0, count, |&steps| steps >= 1), 1);
        let (in_step, go) = (Barrier::new(2), Barrier::new(2));
        let (waits, waiting) = mpsc::channel();
        std::thread::scope(|scope| {
            // The owner holds the run in its second step until `go`.
            let owner = scope.spawn(|| {
                let step = |run: &mut u32| {
                    in_step.wait();
                    go.wait();
                    count(run)
                };
                *relay.advance(|| 0, step, |&steps| steps >= 2)
            });
            in_step.wait();
            // The waiter reads one step, finds the run held, and waits under the lock. The
            // owner then ends its step, and no use steps after it.
            let waiter = scope.spawn(|| {
                let done = |&steps: &u32| {
                    waits.send(()).expect("the test reads each send");
                    steps >= 2
                };
                *relay.advance(|| 0, count, done)
            });
            waiting.recv().expect("the waiter reads the progress");
            go.wait();
            assert_eq!(owner.join().expect("the owner ends"), 2);
            assert_eq!(waiter.join().expect("the waiter ends"), 2);
        });
    }

    #[test]
    fn a_step_that_panics_lets_the_next_use_make_a_new_run() {
        let relay = Relay::<u32, u32>::default();
        assert_eq!(*relay.advance(|| 0, count, |&steps| steps >= 1), 1);
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            relay.advance(|| 0, |_: &mut u32| panic!("a parse fails"), |&steps| steps >= 2)
        }));
        assert!(panicked.is_err());
        // The run from 10 counts on from 10: the run of one step is lost.
        assert_eq!(*relay.advance(|| 10, count, |&steps| steps >= 2), 11);
    }

    #[test]
    fn uses_at_the_same_time_each_get_the_chunks_of_one_check() {
        // Comments across every other cut of one-line chunks, so the check joins some cuts
        // and keeps others. Each round starts a new check, and four uses race on it.
        const USES: usize = 4;
        const ROUNDS: usize = 200;
        let grammar = rust();
        let source = "fn a() {}\n/*\n*/\n".repeat(8);
        let whole =
            checked_starts(&grammar, &text(&source), chunk_starts(&text(&source), 1), usize::MAX);
        for _ in 0..ROUNDS {
            let check = SharedCheck::new(text(&source), 1);
            std::thread::scope(|scope| {
                for n in 0..USES {
                    let (check, grammar, whole) = (&check, &grammar, &whole);
                    scope.spawn(move || {
                        let part = check.get_until(grammar, n * 3);
                        let kept = part.starts.iter().filter(|&&start| start <= n * 3).count();
                        assert_eq!(part.starts[..kept], whole.starts[..kept]);
                        assert_eq!(&check.get(grammar), whole);
                    });
                }
            });
        }
    }

    /// Comments over lines 2..6 and 8..12, with the cuts at 4 and 10 inside them.
    const TWO_COMMENTS: &str =
        "fn a() {}\n\n/* one\n\ntwo\n*/\n\nfn b() {}\n/* three\n\nfour\n*/\n";

    #[test]
    fn only_the_cuts_through_a_line_are_checked() {
        let grammar = rust();
        let text = text(TWO_COMMENTS);
        assert_eq!(clean_starts(&grammar, &text, vec![0, 4, 7, 10], 4), [0, 7, 10]);
        assert_eq!(clean_starts(&grammar, &text, vec![0, 4, 7, 10], usize::MAX), [0, 7]);
    }

    #[test]
    fn short_comments_across_many_cuts_each_join() {
        // Each comment crosses one cut, and each longer span ends inside the next comment.
        let grammar = rust();
        let comment = "/*\n\nx\n*/\n";
        let text = text(&format!("fn a() {{}}\n{}", comment.repeat(6)));
        let starts = (0..6).map(|n| 3 + 4 * n);
        let starts: Vec<usize> = [0].into_iter().chain(starts).collect();
        assert_eq!(clean_starts(&grammar, &text, starts, usize::MAX), [0]);
    }

    #[test]
    fn the_check_after_a_join_finds_the_next_node_across_a_cut() {
        // The comment over lines 1..5 crosses the cut at 3, and the check continues from a
        // function after it. The comment over lines 7..11 crosses the cut at 9.
        let grammar = rust();
        let text = text("fn a() {}\n/*\n\nx\n*/\nfn b() {}\nfn c() {}\n/*\n\nx\n*/\nfn d() {}\n");
        assert_eq!(clean_starts(&grammar, &text, vec![0, 3, 9], usize::MAX), [0]);
    }

    #[test]
    fn the_check_continues_after_a_join_from_an_indented_node() {
        let grammar = rust();
        let text = text(
            "fn a() {}\n/*\n\nx\n*/\n    fn b() {}\n    fn c() {}\n/*\n\nx\n*/\n    fn d() {}\n",
        );
        assert_eq!(clean_starts(&grammar, &text, vec![0, 3, 9], usize::MAX), [0]);
    }

    #[test]
    fn the_check_continues_from_a_line_outside_each_node() {
        // After the join at 3, lines 6 and 7 lie in the string of `b`. From line 7, the
        // `/*` in that string reads as a comment to the `*/` in the string after the cut at
        // 8. The check continues from line 5, and the cut at 8 stays.
        let grammar = rust();
        let text = text(concat!(
            "fn a() {}\n/*\n\nx\n*/\nfn b() {\n    let s = \"\n/*\"; }\n",
            "fn c() -> &'static str { \"*/\" }\nfn d() {}\n",
        ));
        assert_eq!(clean_starts(&grammar, &text, vec![0, 3, 8], usize::MAX), [0, 8]);
    }

    #[test]
    fn joins_with_no_clean_line_after_them_stop_after_check_chunks() {
        // Five comments, each closed on the line that opens the next: every line from 2
        // lies in a comment. The cuts at 3, 6, 9 and 12 join, and the cut at 15 stays.
        let grammar = rust();
        let comments = "\nx\n*/ /*\n".repeat(4);
        let text = text(&format!("fn a() {{}}\n/*\n{comments}\nx\n*/\n"));
        let starts = vec![0, 3, 6, 9, 12, 15];
        assert_eq!(CHECK_CHUNKS, 4);
        assert_eq!(clean_starts(&grammar, &text, starts, usize::MAX), [0, 15]);
    }

    #[test]
    fn a_span_that_ends_inside_the_next_comment_parses_longer() {
        // Lines 0..7 end inside the second comment: the cut at 4 goes by the parse to the end.
        let grammar = rust();
        let text = text(TWO_COMMENTS);
        assert_eq!(clean_starts(&grammar, &text, vec![0, 4, 10], usize::MAX), [0]);
    }

    #[test]
    fn a_source_parses_as_the_same_lines_of_a_text_do() {
        let grammar = rust();
        let crlf = "fn a() {}\r\n// c\r\nlet";
        let from_text = highlight_lines(&grammar, &text(crlf), 0..3);
        let from_source = highlight_source(&grammar, crlf);
        assert_eq!(from_source, from_text);
        // `// c` is line 1 at bytes 0..4: the CRLF is no part of it.
        assert_eq!(named(&grammar, &from_source, 1), [(0..4, "comment")]);
        assert_eq!(highlight_source(&grammar, ""), LineSpans::default());
    }

    #[test]
    fn a_cut_of_some_lines_starts_at_their_first() {
        // Top-level lines at 13 and 25 of lines 10..30, chunks of 4. From 10: none in 14..18,
        // so 14 (13 is before it). From 14: none in 18..22, so 18. From 18: 25 in 22..26. From
        // 25: none in 29..30, so 29. From 29: 33 is past the end.
        let tops = |lines: Range<usize>| (lines.start + 1..lines.end).map(|n| n == 13 || n == 25);
        assert_eq!(cut(10..30, 4, tops(10..30)), [10, 14, 18, 25, 29]);
        assert_eq!(cut(5..5, 4, tops(5..5)), [0; 0]);
        assert!(top_level_line("fn", true));
        assert!(!top_level_line("fn", false), "no blank line before");
        assert!(!top_level_line(" f", true), "indented");
        assert!(!top_level_line("}", true));
        assert!(!top_level_line("</", true));
        assert!(!top_level_line("", true), "a blank line");
    }

    /// The starts [`chunk_end_by`] gives, one chunk after another.
    fn reference_cut(lines: Range<usize>, size: usize, top: impl Fn(usize) -> bool) -> Vec<usize> {
        let mut starts = Vec::new();
        let mut start = lines.start;
        while start < lines.end {
            starts.push(start);
            start = chunk_end_by(lines.end, start, size, &top);
        }
        starts
    }

    #[test]
    fn a_cut_a_line_at_a_time_follows_the_rule_for_every_pattern_of_twelve_lines() {
        const LINES: usize = 12;
        for size in 1..=4 {
            for lines in 0..=LINES {
                for pattern in 0..1_u32 << lines {
                    let top = |n: usize| pattern >> n & 1 == 1;
                    let range = 3..3 + lines;
                    let shifted = |n: usize| top(n - range.start);
                    let tops = (range.start + 1..range.end).map(shifted);
                    assert_eq!(
                        cut(range.clone(), size, tops),
                        reference_cut(range.clone(), size, shifted),
                        "{lines} lines, chunks of {size}, tops {pattern:b}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_line_starts_an_item_unless_it_is_indented_blank_or_closing() {
        assert!(starts_item(Some('f'), Some('n')));
        assert!(starts_item(Some('<'), Some('a')), "an opening tag");
        assert!(starts_item(Some('<'), None));
        assert!(starts_item(Some('/'), Some('/')), "a comment");
        assert!(!starts_item(None, None));
        assert!(!starts_item(Some(' '), Some('f')));
        assert!(!starts_item(Some('\t'), Some('f')));
        assert!(!starts_item(Some('}'), None));
        assert!(!starts_item(Some(')'), Some(';')));
        assert!(!starts_item(Some(']'), None));
        assert!(!starts_item(Some('<'), Some('/')));
    }

    #[test]
    fn a_splice_replaces_lines_with_empty_ones_and_keeps_the_rest() {
        let grammar = rust();
        // Spans on lines 0 (`fn`, `a`, ...), 1 (comment) and 3 (comment).
        let mut spans = highlight_source(&grammar, "fn a() {}\n// b\n\n// d\n");
        let line3 = spans.line(3).to_vec();
        spans.splice(1..3, 3);
        assert_eq!(spans.line(1), []);
        assert_eq!(spans.line(2), []);
        assert_eq!(spans.line(3), []);
        assert_eq!(spans.line(4), line3);
        assert_eq!(named(&grammar, &spans, 0).first(), Some(&(0..2, "keyword")));
        // Removing lines: line 4 moves up to 1.
        spans.splice(1..4, 0);
        assert_eq!(spans.line(1), line3);
        assert_eq!(spans.line(2), []);
        // Past the last line: lines appended.
        spans.splice(9..12, 2);
        assert_eq!(spans.line(1), line3);
        assert_eq!(spans.line(3), []);
    }

    #[test]
    fn without_a_top_level_line_the_chunk_cuts_where_it_must() {
        let text = text("a\nb\nc\nd\ne\nf\n");
        assert_eq!(chunk_end(&text, 0, 2), 2);
        assert_eq!(chunk_end(&text, 4, 2), 6);
    }

    #[test]
    fn a_closing_brace_after_a_blank_line_is_no_cut() {
        // The window is lines 2..4: line 2 is blank, line 3 closes a block.
        let text = text("a\nb\n\n}\n");
        assert_eq!(chunk_end(&text, 0, 2), 2);
    }

    #[test]
    fn a_closing_tag_after_a_blank_line_is_no_cut() {
        // The window is lines 2..4: line 2 is blank, line 3 closes an element.
        let closing = text("<a>\nb\n\n</a>\n");
        assert_eq!(chunk_end(&closing, 0, 2), 2);
        // An opening tag there starts an item.
        let opening = text("<a>\nb\n\n<b>\n");
        assert_eq!(chunk_end(&opening, 0, 2), 3);
    }

    #[test]
    fn a_later_capture_paints_over_an_earlier_one() {
        // `"a\n"` is bytes 8..13; its escape, captured after it, is 10..12.
        let grammar = rust();
        let spans = highlight(&grammar, &text("let s = \"a\\n\";\n"), CHUNK_LINES);
        let line = named(&grammar, &spans, 0);
        let strings: Vec<_> =
            line.iter().filter(|(range, _)| range.start >= 8 && range.end <= 13).cloned().collect();
        assert_eq!(strings, [(8..10, "string"), (10..12, "escape"), (12..13, "string")]);
    }

    #[test]
    fn of_two_captures_of_one_node_the_first_wins() {
        // A doc comment matches `@comment` before `@comment.documentation`.
        let grammar = rust();
        let spans = highlight(&grammar, &text("/// Doc.\nfn a() {}\n"), CHUNK_LINES);
        assert_eq!(named(&grammar, &spans, 0), [(0..8, "comment")]);
    }

    #[test]
    fn a_span_keeps_the_captures_outside_it() {
        // `#[derive(A)]`: the attribute covers 0..12; `[`, `(`, `)` and `]` are brackets in it.
        let grammar = rust();
        let spans = highlight(&grammar, &text("#[derive(A)]\nstruct S;\n"), CHUNK_LINES);
        let line = stacks(&grammar, &spans, 0);
        assert_eq!(line.first().map(|(range, _)| range.clone()), Some(0..1));
        assert!(line.contains(&(1..2, vec!["attribute", "punctuation.bracket"])), "{line:?}");
        assert!(line.iter().all(|(_, names)| names[0] == "attribute"), "{line:?}");
        assert_eq!(line.last().map(|(range, _)| range.end), Some(12));
    }

    #[test]
    fn a_macro_body_parses_as_rust() {
        // `vec![a.len()]`: `len` is bytes 7..10, a method call once the body parses.
        let grammar = rust();
        let spans = highlight(&grammar, &text("let v = vec![a.len()];\n"), CHUNK_LINES);
        let line = named(&grammar, &spans, 0);
        assert!(line.contains(&(15..18, "function.method")), "{line:?}");
        let plain = Grammar::new(
            tree_sitter_rust::LANGUAGE.into(),
            RUST,
            tree_sitter_rust::HIGHLIGHTS_QUERY,
            "",
        )
        .unwrap();
        let spans = highlight(&plain, &text("let v = vec![a.len()];\n"), CHUNK_LINES);
        let line = named(&plain, &spans, 0);
        assert!(!line.iter().any(|(range, _)| *range == (15..18)), "{line:?}");
    }

    #[test]
    fn another_languages_injection_is_left_plain() {
        let grammar = Grammar::new(
            tree_sitter_rust::LANGUAGE.into(),
            "not-rust",
            tree_sitter_rust::HIGHLIGHTS_QUERY,
            tree_sitter_rust::INJECTIONS_QUERY,
        )
        .unwrap();
        let spans = highlight(&grammar, &text("let v = vec![a.len()];\n"), CHUNK_LINES);
        let line = named(&grammar, &spans, 0);
        assert!(!line.iter().any(|(range, _)| *range == (15..18)), "{line:?}");
    }

    #[test]
    fn an_injection_of_another_language_parses_with_its_grammar() {
        // `"a + b"` is bytes 8..15; `a` and `b` parse as identifiers of `inner`.
        let mut grammar = host(INJECT_INNER);
        grammar.inject(INNER, inner()).unwrap();
        let spans = highlight(&grammar, &text("let s = \"a + b\";\n"), CHUNK_LINES);
        assert_eq!(
            stacks(&grammar, &spans, 0),
            [
                (8..9, vec!["string"]),
                (9..10, vec!["string", "inner.name"]),
                (10..13, vec!["string"]),
                (13..14, vec!["string", "inner.name"]),
                (14..15, vec!["string"]),
            ]
        );
    }

    #[test]
    fn without_its_grammar_an_injection_is_plain() {
        let grammar = host(INJECT_INNER);
        let spans = highlight(&grammar, &text("let s = \"a + b\";\n"), CHUNK_LINES);
        assert_eq!(stacks(&grammar, &spans, 0), [(8..15, vec!["string"])]);
    }

    #[test]
    fn an_injected_grammar_injects_nothing_itself() {
        // The string holds `vec![a.len()]`: as Rust with its injections, `len` (bytes
        // 16..19) is a method call. Injected, the macro body stays unparsed.
        let mut grammar = host(INJECT_INNER);
        grammar.inject(INNER, Arc::new(rust())).unwrap();
        let spans = highlight(&grammar, &text("let s = \"vec![a.len()]\";\n"), CHUNK_LINES);
        let line = named(&grammar, &spans, 0);
        assert!(line.contains(&(9..13, "function.macro")), "{line:?}");
        // Innermost, `len` keeps the host's string capture.
        assert!(line.contains(&(16..19, "string")), "{line:?}");
    }

    #[test]
    fn the_injected_languages_are_the_others_each_once() {
        let grammar = host(
            "((string_content) @injection.content (#set! injection.language \"inner\"))
             ((line_comment) @injection.content (#set! injection.language \"inner\"))
             ((block_comment) @injection.content (#set! injection.language \"rust\"))
             ((char_literal) @injection.content (#set! injection.language \"other\"))
             ((raw_string_literal) @injection.content
               (#set! injection.language \"combined\") (#set! injection.combined))",
        );
        assert_eq!(
            grammar.injected_languages().collect::<Vec<_>>(),
            ["inner", "other", "combined"]
        );
        assert_eq!(rust().injected_languages().count(), 0);
    }

    const MARKDOWN: &str = "markdown";
    /// Markdown's injections as gpui-component has them: fences by their info string, and
    /// inline text combined.
    const MARKDOWN_INJECTIONS: &str = "
        (fenced_code_block
          (info_string (language) @injection.language)
          (code_fence_content) @injection.content)
        ((inline) @injection.content
          (#set! injection.language \"markdown_inline\")
          (#set! injection.combined))";

    /// Markdown with an inline grammar that captures code spans and emphasis, and Rust.
    fn markdown() -> Grammar {
        let mut grammar = Grammar::new(
            tree_sitter_md::LANGUAGE.into(),
            MARKDOWN,
            "(fenced_code_block_delimiter) @delimiter",
            MARKDOWN_INJECTIONS,
        )
        .expect("the Markdown queries compile");
        let inline = Grammar::new(
            tree_sitter_md::INLINE_LANGUAGE.into(),
            MARKDOWN_INLINE,
            "(code_span) @code (emphasis) @em",
            "",
        )
        .expect("the inline query compiles");
        grammar.inject(MARKDOWN_INLINE, Arc::new(inline)).unwrap();
        grammar.inject(RUST, Arc::new(rust())).unwrap();
        grammar
    }

    #[test]
    fn a_combined_injection_parses_its_matches_as_one_text() {
        let grammar = markdown();
        let spans = highlight(&grammar, &text("a *b*\n\n`c` d\n"), CHUNK_LINES);
        assert_eq!(stacks(&grammar, &spans, 0), [(2..5, vec!["em"])]);
        assert_eq!(stacks(&grammar, &spans, 2), [(0..3, vec!["code"])]);
    }

    #[test]
    fn a_fence_parses_with_the_grammar_its_info_string_names() {
        let grammar = markdown();
        let spans = highlight(&grammar, &text("```rust\nfn a() {}\n```\n"), CHUNK_LINES);
        assert_eq!(stacks(&grammar, &spans, 0), [(0..3, vec!["delimiter"])]);
        let body = named(&grammar, &spans, 1);
        assert!(body.contains(&(0..2, "keyword")), "{body:?}");
        assert!(body.contains(&(3..4, "function")), "{body:?}");
    }

    /// Resolves `rs` to Rust, as the editors' registry does.
    fn rs_is_rust(name: &str) -> Option<&'static str> {
        (name == "rs").then_some(RUST)
    }

    #[test]
    fn a_fence_takes_the_language_its_alias_resolves_to() {
        let source = text("```rs\nfn a() {}\n```\n");
        let grammar = markdown();
        let spans = highlight(&grammar, &source, CHUNK_LINES);
        assert_eq!(stacks(&grammar, &spans, 1), [], "no resolver, no alias");
        let mut grammar = markdown();
        grammar.set_resolver(rs_is_rust);
        let spans = highlight(&grammar, &source, CHUNK_LINES);
        assert!(named(&grammar, &spans, 1).contains(&(0..2, "keyword")));
    }

    #[test]
    fn an_info_string_past_the_longest_name_is_no_language() {
        let mut grammar = markdown();
        grammar.set_resolver(|_| Some(RUST));
        let at_limit = "r".repeat(MAX_LANGUAGE_BYTES);
        let past = "r".repeat(MAX_LANGUAGE_BYTES + 1);
        for (info, coloured) in [(at_limit, true), (past, false)] {
            let spans =
                highlight(&grammar, &text(&format!("```{info}\nfn a() {{}}\n```\n")), CHUNK_LINES);
            assert_eq!(!stacks(&grammar, &spans, 1).is_empty(), coloured, "{} bytes", info.len());
        }
    }

    /// Builds made by [`counted_rust`].
    static BUILDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    fn counted_rust(name: &str) -> Option<Grammar> {
        BUILDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        (name == RUST).then(rust)
    }

    fn builds() -> usize {
        BUILDS.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Markdown with Rust injected lazily, through [`counted_rust`].
    fn markdown_lazy_rust() -> Grammar {
        let mut grammar = markdown_md_host();
        grammar.inject_lazy(RUST, counted_rust).unwrap();
        grammar
    }

    #[test]
    fn a_lazy_grammar_builds_once_and_only_when_the_text_names_it() {
        let grammar = markdown_lazy_rust();
        let python = highlight(&grammar, &text("# a\n\n```py\nb\n```\n"), CHUNK_LINES);
        assert_eq!(stacks(&grammar, &python, 3), [], "no grammar for `py`");
        assert_eq!(builds(), 0, "no fence names Rust");
        let source = text("```rust\nfn a() {}\n```\n");
        let spans = highlight(&grammar, &source, CHUNK_LINES);
        assert_eq!(builds(), 1);
        let body = named(&grammar, &spans, 1);
        assert!(body.contains(&(0..2, "keyword")), "{body:?}");
        assert_eq!(highlight(&grammar, &source, CHUNK_LINES), spans);
        assert_eq!(builds(), 1, "built once");
    }

    #[test]
    fn a_lazy_grammar_takes_a_block_of_capture_indexes() {
        // The host has one capture; each lazy grammar after it takes `LAZY_CAPTURES`.
        let mut grammar = markdown_lazy_rust();
        grammar.inject_lazy("other", |_| None).unwrap();
        assert_eq!(grammar.capture_count(), 1 + 2 * LAZY_CAPTURES);
        let spans = highlight(&grammar, &text("```rust\nfn a() {}\n```\n"), CHUNK_LINES);
        let rust = rust();
        assert_eq!(grammar.capture_name(1), rust.query.capture_names().first().copied());
        assert_eq!(grammar.capture_name(1 + LAZY_CAPTURES), None, "`other` never builds");
        assert!(named(&grammar, &spans, 1).contains(&(0..2, "keyword")));
    }

    #[test]
    fn a_lazy_grammar_that_does_not_build_or_overflows_its_block_is_plain() {
        let fence = text("```rust\nfn a() {}\n```\n");
        let mut none = markdown_md_host();
        none.inject_lazy(RUST, |_| None).unwrap();
        assert_eq!(stacks(&none, &highlight(&none, &fence, CHUNK_LINES), 1), []);
        let mut wide = markdown_md_host();
        wide.inject_lazy(RUST, |_| {
            let query: String = (0..=LAZY_CAPTURES)
                .map(|n| "(identifier) @c".to_owned() + &n.to_string() + "\n")
                .collect();
            Grammar::new(tree_sitter_rust::LANGUAGE.into(), RUST, &query, "").ok()
        })
        .unwrap();
        assert_eq!(stacks(&wide, &highlight(&wide, &fence, CHUNK_LINES), 1), []);
    }

    #[test]
    fn a_lazy_grammar_past_the_capture_limit_is_refused() {
        let mut grammar = markdown_md_host();
        let fits = (usize::from(NO_CAPTURE) - 1 - 1) / LAZY_CAPTURES;
        for _ in 0..fits {
            grammar.inject_lazy(RUST, |_| None).unwrap();
        }
        let error = grammar.inject_lazy(RUST, |_| None).expect_err("the block overflows a span");
        assert!(
            matches!(error, GrammarError::Captures(total) if total == 1 + (fits + 1) * LAZY_CAPTURES),
            "{error:?}"
        );
    }

    fn markdown_md_host() -> Grammar {
        Grammar::new(
            tree_sitter_md::LANGUAGE.into(),
            MARKDOWN,
            "(fenced_code_block_delimiter) @delimiter",
            MARKDOWN_INJECTIONS,
        )
        .expect("the Markdown queries compile")
    }

    #[test]
    fn a_grammar_names_languages_when_its_injections_capture_one() {
        assert!(markdown().names_languages());
        assert!(!host(INJECT_INNER).names_languages());
        assert!(!rust().names_languages());
    }

    /// A `tree_sitter::Range` over `bytes` on row 0.
    fn ts_range(bytes: Range<usize>) -> tree_sitter::Range {
        let point = |column| tree_sitter::Point { row: 0, column };
        tree_sitter::Range {
            start_byte: bytes.start,
            end_byte: bytes.end,
            start_point: point(bytes.start),
            end_point: point(bytes.end),
        }
    }

    fn ranges(bytes: &[Range<usize>]) -> Vec<tree_sitter::Range> {
        bytes.iter().cloned().map(ts_range).collect()
    }

    fn bytes(ranges: &[tree_sitter::Range]) -> Vec<Range<usize>> {
        ranges.iter().map(|range| range.start_byte..range.end_byte).collect()
    }

    #[test]
    fn inline_markdown_keeps_the_bytes_between_its_ranges() {
        let joined = joined_ranges(MARKDOWN_INLINE, ranges(&[2..4, 7..9, 9..12]));
        assert_eq!(bytes(&joined), [2..4, 4..7, 7..9, 9..12]);
        assert_eq!(joined[1].start_point.column, 4);
        assert_eq!(joined[1].end_point.column, 7);
        let other = joined_ranges(RUST, ranges(&[2..4, 7..9]));
        assert_eq!(bytes(&other), [2..4, 7..9]);
    }

    #[test]
    fn inline_markdown_skips_a_range_with_no_markup() {
        let source = b"plain words. *a* `b` [c](d) <e> !f ~g~ $h$ _i_";
        let kept = |range: Range<usize>| includes(MARKDOWN_INLINE, &ts_range(range), source);
        assert!(!kept(0..12), "prose alone");
        for (at, byte) in source.iter().enumerate().skip(12) {
            if !byte.is_ascii_whitespace() && !byte.is_ascii_alphabetic() {
                assert!(kept(at..at + 1), "{:?}", char::from(*byte));
            }
        }
        assert!(includes(RUST, &ts_range(0..12), source), "other languages keep all");
    }

    #[test]
    fn an_injection_past_the_capture_limit_is_refused() {
        let mut grammar = host(INJECT_INNER);
        let inner = Arc::new(rust());
        let each = inner.query.capture_names().len();
        // The host has one capture. The injection that takes the total to `NO_CAPTURE` or
        // more is refused, and the grammar keeps the ones before it.
        let fits = (usize::from(NO_CAPTURE) - 1 - 1) / each;
        for _ in 0..fits {
            grammar.inject(INNER, Arc::clone(&inner)).unwrap();
        }
        let error =
            grammar.inject(INNER, Arc::clone(&inner)).expect_err("the captures overflow a span");
        assert!(
            matches!(error, GrammarError::Captures(total) if total == 1 + (fits + 1) * each),
            "{error:?}"
        );
        // The last capture of the last injection that fit is the grammar's last.
        assert_eq!(grammar.capture_name(fits * each), inner.query.capture_names().last().copied());
        assert_eq!(grammar.capture_name(1 + fits * each), None);
    }

    #[test]
    fn captures_merge_in_order_of_their_start() {
        // An injected capture over 0..4 comes after a host capture over 1..2 in match order,
        // but starts first, so it is the outer one.
        let mut paint = vec![NO_CAPTURES; 4];
        paint_items(&mut paint, vec![(1..2, 5), (0..4, 9), (1..2, 6)]);
        assert_eq!(
            paint,
            [
                [9, NO_CAPTURE, NO_CAPTURE],
                [9, 5, 6],
                [9, NO_CAPTURE, NO_CAPTURE],
                [9, NO_CAPTURE, NO_CAPTURE],
            ]
        );
    }

    #[test]
    fn a_capture_repeated_in_later_matches_counts_once() {
        // Kotlin's query matches `"${" … "}"` once per pair of interpolations in a string,
        // so `${` is captured again in matches between which other captures fall. Repeated,
        // it would fill the stack and push out the string under it. The added pattern
        // captures `}` a second time, as a bracket.
        let query = [
            tree_sitter_kotlin_sg::HIGHLIGHTS_QUERY,
            "\n(interpolation_expression_end) @punctuation.bracket\n",
        ]
        .concat();
        let grammar = Grammar::new(tree_sitter_kotlin_sg::LANGUAGE.into(), "kotlin", &query, "")
            .expect("Kotlin's query compiles");
        let spans = highlight(&grammar, &text("val a = \"${b} ${c}\"\n"), CHUNK_LINES);
        let stacks = stacks(&grammar, &spans, 0);
        let at = |bytes: Range<usize>| {
            stacks.iter().find(|(range, _)| *range == bytes).map(|(_, names)| names.clone())
        };
        // `${` at 9..11 and 14..16, `}` at 12..13 and 17..18.
        for bytes in [9..11, 12..13, 14..16] {
            assert_eq!(
                at(bytes.clone()),
                Some(vec!["string", "punctuation.special"]),
                "{bytes:?}: {stacks:?}"
            );
        }
        // The bracket pattern captures the last `}` too, in a match after other captures, so
        // it counts as a second capture of the node; the first `}`'s comes
        // straight after its special capture and drops.
        assert_eq!(
            at(17..18),
            Some(vec!["string", "punctuation.special", "punctuation.bracket"]),
            "{stacks:?}"
        );
    }

    #[test]
    fn a_deep_nest_keeps_its_innermost_captures() {
        let mut stack = NO_CAPTURES;
        for capture in 0..5 {
            push(&mut stack, capture);
        }
        assert_eq!(stack, [2, 3, 4]);
        let mut short = NO_CAPTURES;
        push(&mut short, 7);
        assert_eq!(short, [7, NO_CAPTURE, NO_CAPTURE]);
    }

    #[test]
    fn a_top_level_line_follows_a_blank_one() {
        // The window is lines 2..4: line 2 is indented, line 3 follows a non-blank line.
        let text = text("a\nb\n  c\nd\n\ne\n");
        assert_eq!(chunk_end(&text, 0, 2), 2);
    }

    #[test]
    fn a_bad_query_is_refused() {
        let error = Grammar::new(tree_sitter_rust::LANGUAGE.into(), RUST, "(no_such_node) @x", "")
            .expect_err("the node type is unknown");
        assert!(matches!(error, GrammarError::Query(_)), "{error:?}");
        let error = Grammar::new(
            tree_sitter_rust::LANGUAGE.into(),
            RUST,
            tree_sitter_rust::HIGHLIGHTS_QUERY,
            "(no_such_node) @injection.content",
        )
        .expect_err("the node type is unknown");
        assert!(matches!(error, GrammarError::Injections(_)), "{error:?}");
    }
}
