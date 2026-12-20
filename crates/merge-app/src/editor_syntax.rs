//! The syntax colours of the result and diff editors (`docs/DESIGN.md` §F4.1). The
//! highlighter cuts the text into chunks as the top panes do and parses the chunks on screen,
//! both off the UI thread. An edit parses its chunk again; until that lands, the chunk keeps
//! its old spans, with none on the edited lines. A check of the cuts, first of all of them and
//! then of those near each edit, joins the chunks on both sides of a cut inside a node.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::input::{
    FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, InputHighlighterFactory, Rope,
    RopeExt as _,
};
use gpui_kit::component::input::EditorState;
use gpui_kit::{AsyncApp, Context, HighlightStyle, SharedString, WeakEntity, Window};
use merge_core::text::Text;
use merge_syntax::syntax::{self, CHUNK_LINES, Cut, LineSpans};
use merge_view::chunks::{ChunkId, ChunkedSpans, Limits};

use crate::syntax::LazyGrammar;

/// A chunk that an edit makes longer than this is cut again.
const MAX_CHUNK_LINES: usize = 2 * CHUNK_LINES;

/// A factory that gives editors of language `name` a chunked highlighter of `grammar`, and
/// editors of any other language none.
pub(crate) fn factory(name: &'static str, grammar: Arc<LazyGrammar>) -> InputHighlighterFactory {
    Rc::new(move |language: &str| {
        (language == name).then(|| {
            let highlighter: Box<dyn InputHighlighter> =
                Box::new(ChunkedHighlighter::new(name, Arc::clone(&grammar)));
            highlighter
        })
    })
}

/// The first line of each chunk of lines `lines` of `text`, `chunk_lines` lines or a little
/// more each, as `syntax::chunk_starts` cuts a [`merge_core::text::Text`]. One pass over the
/// text's bytes.
pub(crate) fn cut(text: &Rope, lines: Range<usize>, chunk_lines: usize) -> Vec<usize> {
    let count = text.lines_len();
    let lines = lines.start.min(count)..lines.end.min(count);
    let offset = |row: usize| {
        if row >= count { text.len() } else { text.line_start_offset(row) }
    };
    let mut cut = Cut::new(lines.clone(), chunk_lines);
    let mut first = true;
    let mut after_blank = false;
    let mut line = |head: (Option<char>, Option<char>), blank: bool| {
        if !first {
            cut.line(syntax::starts_item(head.0, head.1) && after_blank);
        }
        first = false;
        after_blank = blank;
    };
    let mut scan = LineScan::new();
    for chunk in text.slice(offset(lines.start)..offset(lines.end)).chunks() {
        scan.feed(chunk, &mut line);
    }
    scan.end(&mut line);
    cut.finish()
}

/// What [`cut`] needs of each line, read across the rope's chunks: its first two characters
/// and whether it is blank.
struct LineScan {
    head: (Option<char>, Option<char>),
    blank: bool,
    /// The line is decided; the rest of it up to its `\n` is skipped.
    decided: bool,
}

impl LineScan {
    const fn new() -> Self {
        Self { head: (None, None), blank: true, decided: false }
    }

    fn feed(&mut self, chunk: &str, line: &mut impl FnMut((Option<char>, Option<char>), bool)) {
        let mut rest = chunk;
        while !rest.is_empty() {
            if self.decided {
                let Some(at) = rest.find('\n') else {
                    return;
                };
                self.end(line);
                rest = &rest[at + 1..];
                continue;
            }
            let mut taken = rest.len();
            for (at, c) in rest.char_indices() {
                if c == '\n' {
                    self.end(line);
                    taken = at + 1;
                    break;
                }
                match self.head {
                    (None, _) => self.head.0 = Some(c),
                    (Some(_), None) => self.head.1 = Some(c),
                    (Some(_), Some(_)) => {}
                }
                self.blank &= c.is_whitespace();
                if self.head.1.is_some() && !self.blank {
                    self.decided = true;
                    taken = at + c.len_utf8();
                    break;
                }
            }
            rest = &rest[taken..];
        }
    }

    /// The line ends; the next starts.
    fn end(&mut self, line: &mut impl FnMut((Option<char>, Option<char>), bool)) {
        line(self.head, self.blank);
        *self = Self::new();
    }
}

/// A cut of one version of an editor's text, to run off the UI thread.
pub(crate) struct EditorCut {
    version: u64,
    text: Rope,
}

impl EditorCut {
    /// The chunks' first lines and the text's line count.
    pub(crate) fn run(&self) -> (Vec<usize>, usize) {
        let count = self.text.lines_len();
        (cut(&self.text, 0..count, CHUNK_LINES), count)
    }
}

/// One chunk's lines, to parse off the UI thread.
pub(crate) struct EditorParse {
    id: ChunkId,
    grammar: Arc<LazyGrammar>,
    /// The editor's text, whose clone is O(1), and the bytes of the chunk in it.
    text: Rope,
    bytes: Range<usize>,
}

impl EditorParse {
    /// The chunk's spans; none when the grammar does not build.
    pub(crate) fn run(&self) -> Option<LineSpans> {
        let grammar = self.grammar.get()?;
        Some(syntax::highlight_source(&grammar, &self.text.slice(self.bytes.clone()).to_string()))
    }
}

/// A check of the cuts of one version of an editor's text, to run off the UI thread. It
/// copies the lines it reads, and cuts each chunk longer than [`MAX_CHUNK_LINES`] again,
/// there too.
pub(crate) struct EditorCheck {
    grammar: Arc<LazyGrammar>,
    /// The editor's text, whose clone is O(1).
    text: Rope,
    /// The first lines of the chunks that the check reads, and the line after them.
    starts: Vec<usize>,
    end: usize,
    /// The last line whose chunk end is checked.
    through: usize,
}

/// The chunks of a window of lines after a check.
pub(crate) struct Checked {
    pub(crate) lines: Range<usize>,
    pub(crate) starts: Vec<usize>,
}

impl EditorCheck {
    /// The chunks of the lines the check reads: each long chunk to the edited lines cut
    /// again, without the cuts that fall inside a node, to the cut where the unproven text
    /// reaches [`syntax::UNPROVEN_BYTES`].
    pub(crate) fn run(&self) -> Checked {
        let lines = self.starts.first().copied().unwrap_or(0)..self.end;
        let ends = self.starts.iter().skip(1).copied().chain([self.end]);
        let mut through = self.through;
        let mut starts = Vec::with_capacity(self.starts.len());
        for (start, end) in self.starts.iter().copied().zip(ends) {
            if start <= self.through && end - start > MAX_CHUNK_LINES {
                starts.extend(cut(&self.text, start..end, CHUNK_LINES));
                through = through.max(end - 1);
            } else {
                starts.push(start);
            }
        }
        let base = lines.start;
        let window = Text::from_utf8(slice(&self.text, lines.clone()));
        let relative = starts.iter().map(|start| start - base).collect();
        let Some(grammar) = self.grammar.get() else {
            return Checked { lines, starts };
        };
        // The check stops at the cut where the unproven text reaches the budget, as the top
        // panes' check does. The cuts after it stay as they are.
        let clean =
            syntax::checked_starts_until(&grammar, &window, relative, through.saturating_sub(base));
        Checked { lines, starts: clean.starts.into_iter().map(|start| start + base).collect() }
    }
}

/// The bytes of lines `lines` of `text`.
fn bytes(text: &Rope, lines: Range<usize>) -> Range<usize> {
    let count = text.lines_len();
    let offset = |row: usize| if row >= count { text.len() } else { text.line_start_offset(row) };
    offset(lines.start)..offset(lines.end)
}

/// Lines `lines` of `text`.
fn slice(text: &Rope, lines: Range<usize>) -> String {
    text.slice(bytes(text, lines)).to_string()
}

/// An editor's text and its spans, chunk by chunk.
pub(crate) struct EditorSyntax {
    grammar: Arc<LazyGrammar>,
    /// The text as of the last update; a clone is O(1).
    text: Rope,
    /// Counts the updates, so a cut of an older text is known.
    version: u64,
    /// None until the cut of the text lands.
    chunks: Option<ChunkedSpans>,
    cut_wanted: bool,
    cutting: bool,
    /// The lines whose cuts, and the first cut after them, a check must read; none when all
    /// are checked or in the check that runs.
    unchecked: Option<Range<usize>>,
    check: Check,
}

/// The state of the check of the cuts.
enum Check {
    Idle,
    /// A check runs. Its result applies to the text after the edits since it started.
    Running(Running),
    /// A check runs on chunks that a reset has removed. Its result applies to nothing.
    Stale,
}

/// A check that runs, and what the text has done since it started.
struct Running {
    /// The unchecked lines that the check reads, moved by the edits since.
    unchecked: Range<usize>,
    /// The edits since the check started, in order.
    edits: Vec<RowEdit>,
}

/// An edit of the lines of a text: lines `old` became `count` lines from `old.start`.
#[derive(Debug)]
struct RowEdit {
    old: Range<usize>,
    count: usize,
}

impl RowEdit {
    /// The last line of the edit, after it.
    const fn new_end(&self) -> usize {
        self.old.start + self.count - 1
    }

    /// Where line `line` is after the edit. A line inside the edit goes to its last line.
    fn moved(&self, line: usize) -> usize {
        match line {
            _ if line <= self.old.start => line,
            _ if line >= self.old.end => line + self.count - self.old.len(),
            _ => self.new_end(),
        }
    }

    /// Lines `lines`, moved by the edit and widened to hold the edited lines.
    fn widened(&self, lines: &Range<usize>) -> Range<usize> {
        self.moved(lines.start).min(self.old.start)..self.moved(lines.end).max(self.new_end() + 1)
    }

    /// Where the chunk that starts at line `start` starts after the edit. None when the
    /// edit joins it to the chunk before it, as `ChunkedSpans::edit` does.
    fn chunk_start(&self, start: usize) -> Option<usize> {
        (start <= self.old.start || start >= self.old.end).then(|| self.moved(start))
    }
}

/// `checked`, moved by `edits` in order. Each chunk start inside an edit goes. None when an
/// edit joins the first line of `checked.lines`, or the line after them, to a chunk before.
fn moved_through(mut checked: Checked, edits: &[RowEdit]) -> Option<Checked> {
    for edit in edits {
        checked.lines =
            edit.chunk_start(checked.lines.start)?..edit.chunk_start(checked.lines.end)?;
        checked.starts.retain(|&start| edit.chunk_start(start).is_some());
        for start in &mut checked.starts {
            *start = edit.moved(*start);
        }
    }
    Some(checked)
}

impl EditorSyntax {
    pub(crate) fn new(grammar: Arc<LazyGrammar>) -> Self {
        Self {
            grammar,
            text: Rope::new(),
            version: 0,
            chunks: None,
            cut_wanted: false,
            cutting: false,
            unchecked: None,
            check: Check::Idle,
        }
    }

    /// The text is `text` after `edit`. Until the first cut lands, and when the edit's rows
    /// do not match the chunks, the text cuts afresh.
    pub(crate) fn update(&mut self, edit: &InputEdit, text: &Rope) {
        self.text = text.clone();
        self.version += 1;
        let Some(chunks) = &mut self.chunks else {
            self.cut_wanted = true;
            return;
        };
        let start = edit.start_position.row;
        let new_end = edit.new_end_position.row.max(start);
        let row_edit =
            RowEdit { old: start..edit.old_end_position.row + 1, count: new_end - start + 1 };
        chunks.edit(row_edit.old.clone(), row_edit.count);
        self.unchecked = Some(match self.unchecked.take() {
            Some(lines) => row_edit.widened(&lines),
            None => start..new_end + 1,
        });
        if let Check::Running(running) = &mut self.check {
            running.unchecked = row_edit.widened(&running.unchecked);
            running.edits.push(row_edit);
        }
        if chunks.line_count() != text.lines_len() {
            tracing::debug!("an edit's rows do not match the text; the chunks cut afresh");
            self.reset(text);
        }
    }

    /// The text is `text`, to cut afresh; it draws plain until the cut lands.
    pub(crate) fn reset(&mut self, text: &Rope) {
        self.text = text.clone();
        self.version += 1;
        self.chunks = None;
        self.cut_wanted = true;
        self.unchecked = None;
        if let Check::Running(_) = self.check {
            self.check = Check::Stale;
        }
    }

    /// The cut to run, when one is wanted and none runs.
    pub(crate) fn take_cut(&mut self) -> Option<EditorCut> {
        if !self.cut_wanted || self.cutting {
            return None;
        }
        self.cut_wanted = false;
        self.cutting = true;
        Some(EditorCut { version: self.version, text: self.text.clone() })
    }

    /// The cut of version `version` has landed. A cut of an older text is dropped, and the
    /// text cuts again.
    pub(crate) fn cut_landed(&mut self, version: u64, starts: Vec<usize>, line_count: usize) {
        self.cutting = false;
        if version == self.version {
            self.chunks = Some(ChunkedSpans::new(starts, line_count, Limits::DEFAULT));
            self.unchecked = Some(0..line_count);
        } else {
            self.cut_wanted = true;
        }
    }

    /// Runs that cover `range` in order, each line's syntax styles resolved by `resolver` and
    /// default styles between them. Its lines' chunks queue.
    pub(crate) fn styles(
        &mut self,
        range: &Range<usize>,
        resolver: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut runs = Vec::new();
        let mut at = range.start;
        let Some(chunks) = &mut self.chunks else {
            return vec![(range.clone(), HighlightStyle::default())];
        };
        let first = self.text.offset_to_point(range.start).row;
        let last = self.text.offset_to_point(range.end).row;
        let rows = first..=last.min(self.text.lines_len().saturating_sub(1));
        for row in rows.clone() {
            chunks.want(row);
        }
        // A chunk's parse builds the grammar, so the grammar is built before any spans land.
        let Some(grammar) = self.grammar.built() else {
            return vec![(range.clone(), HighlightStyle::default())];
        };
        for row in rows {
            let Some(spans) = chunks.line(row) else {
                continue;
            };
            let line_start = self.text.line_start_offset(row);
            let line_end = line_start + self.text.slice_line(row).len();
            for span in spans {
                let start = (line_start + span.range().start).max(at);
                let end = (line_start + span.range().end).min(line_end).min(range.end);
                if start >= end {
                    continue;
                }
                let style = span
                    .captures()
                    .filter_map(|capture| resolver.style(grammar.capture_name(capture)?))
                    .reduce(HighlightStyle::highlight);
                let Some(style) = style else {
                    continue;
                };
                if start > at {
                    runs.push((at..start, HighlightStyle::default()));
                }
                runs.push((start..end, style));
                at = end;
            }
        }
        if at < range.end {
            runs.push((at..range.end, HighlightStyle::default()));
        }
        runs
    }

    /// A queued chunk to parse now, while a parse is free.
    pub(crate) fn next_parse(&mut self) -> Option<EditorParse> {
        let (id, lines) = self.chunks.as_mut()?.next_parse()?;
        let bytes = bytes(&self.text, lines);
        Some(EditorParse { id, grammar: Arc::clone(&self.grammar), text: self.text.clone(), bytes })
    }

    /// The check of the ends of the chunks that hold the unchecked lines, when one is due
    /// and none runs. A check span of [`syntax::CHECK_CHUNKS`] chunks that holds an edited
    /// line can decide another cut. Thus the check reads from `CHECK_CHUNKS - 1` chunks
    /// before the chunk that holds the first line to `CHECK_CHUNKS` chunks past the chunk
    /// that holds the last.
    pub(crate) fn take_check(&mut self) -> Option<EditorCheck> {
        if !matches!(self.check, Check::Idle) {
            return None;
        }
        let chunks = self.chunks.as_ref()?;
        let lines = self.unchecked.take()?;
        let starts: Vec<usize> = chunks.starts().collect();
        let through = lines.end.saturating_sub(1).max(lines.start);
        let chunk_of =
            |line: usize| starts.partition_point(|&start| start <= line).saturating_sub(1);
        let first = chunk_of(lines.start).saturating_sub(syntax::CHECK_CHUNKS - 1);
        let last = (chunk_of(through) + 1 + syntax::CHECK_CHUNKS).min(starts.len());
        self.check = Check::Running(Running { unchecked: lines, edits: Vec::new() });
        Some(EditorCheck {
            grammar: Arc::clone(&self.grammar),
            text: self.text.clone(),
            end: starts.get(last).copied().unwrap_or(chunks.line_count()),
            starts: starts[first..last].to_vec(),
            through,
        })
    }

    /// The check has landed: its lines take the chunks it gives, moved by the edits since it
    /// started. The edited lines stay unchecked. When an edit joins an end of its lines to
    /// another chunk, the chunks stay, and its lines check again.
    pub(crate) fn check_landed(&mut self, checked: Checked) {
        let Check::Running(running) = std::mem::replace(&mut self.check, Check::Idle) else {
            return;
        };
        let Some(chunks) = &mut self.chunks else {
            return;
        };
        let Some(checked) = moved_through(checked, &running.edits) else {
            tracing::debug!("an edit joined an end of the checked lines; they check again");
            self.unchecked = Some(match self.unchecked.take() {
                Some(lines) => {
                    lines.start.min(running.unchecked.start)..lines.end.max(running.unchecked.end)
                }
                None => running.unchecked,
            });
            return;
        };
        chunks.recut(checked.lines, &checked.starts);
    }

    pub(crate) fn landed(&mut self, id: ChunkId, spans: Option<LineSpans>) {
        if let Some(chunks) = &mut self.chunks {
            chunks.landed(id, spans);
        }
    }

    #[cfg(test)]
    pub(crate) fn pending(&self) -> usize {
        self.chunks.as_ref().map_or(0, ChunkedSpans::pending)
    }
}

/// Where a highlighter's parses run, and the editor they redraw.
#[derive(Clone)]
struct Spawner {
    cx: AsyncApp,
    editor: WeakEntity<EditorState>,
}

/// An editor highlighter over [`EditorSyntax`].
struct ChunkedHighlighter {
    language: SharedString,
    syntax: Rc<RefCell<EditorSyntax>>,
    spawner: Option<Spawner>,
}

impl ChunkedHighlighter {
    fn new(language: &'static str, grammar: Arc<LazyGrammar>) -> Self {
        Self {
            language: SharedString::new_static(language),
            syntax: Rc::new(RefCell::new(EditorSyntax::new(grammar))),
            spawner: None,
        }
    }

    fn start(&self) {
        if let Some(spawner) = &self.spawner {
            start(&self.syntax, spawner);
        }
    }
}

/// Check the cuts, cut the text and parse the queued chunks off the UI thread; the editor
/// redraws as each lands.
fn start(syntax: &Rc<RefCell<EditorSyntax>>, spawner: &Spawner) {
    let check = syntax.borrow_mut().take_check();
    if let Some(check) = check {
        let syntax = Rc::clone(syntax);
        let spawner = spawner.clone();
        spawner
            .cx
            .clone()
            .spawn(async move |cx| {
                let checked = cx.background_executor().spawn(async move { check.run() }).await;
                syntax.borrow_mut().check_landed(checked);
                start(&syntax, &spawner);
                if spawner.editor.update(cx, |_, cx| cx.notify()).is_err() {
                    // The editor has closed; nothing shows the colours.
                    tracing::trace!("a check landed after its editor closed");
                }
            })
            .detach();
    }
    let job = syntax.borrow_mut().take_cut();
    if let Some(job) = job {
        let syntax = Rc::clone(syntax);
        let spawner = spawner.clone();
        spawner
            .cx
            .clone()
            .spawn(async move |cx| {
                let version = job.version;
                let (starts, count) =
                    cx.background_executor().spawn(async move { job.run() }).await;
                syntax.borrow_mut().cut_landed(version, starts, count);
                start(&syntax, &spawner);
                if spawner.editor.update(cx, |_, cx| cx.notify()).is_err() {
                    // The editor has closed; nothing shows the colours.
                    tracing::trace!("a cut landed after its editor closed");
                }
            })
            .detach();
    }
    loop {
        let Some(parse) = syntax.borrow_mut().next_parse() else {
            return;
        };
        let syntax = Rc::clone(syntax);
        let spawner = spawner.clone();
        spawner
            .cx
            .clone()
            .spawn(async move |cx| {
                let id = parse.id;
                let spans = cx.background_executor().spawn(async move { parse.run() }).await;
                syntax.borrow_mut().landed(id, spans);
                start(&syntax, &spawner);
                if spawner.editor.update(cx, |_, cx| cx.notify()).is_err() {
                    // The editor has closed; nothing shows the colours.
                    tracing::trace!("a chunk landed after its editor closed");
                }
            })
            .detach();
    }
}

impl InputHighlighter for ChunkedHighlighter {
    fn language(&self) -> SharedString {
        self.language.clone()
    }

    fn update(
        &mut self,
        edit: Option<InputEdit>,
        text: &Rope,
        _folding: bool,
        _window: &mut Window,
        cx: &mut Context<EditorState>,
    ) {
        self.spawner.get_or_insert_with(|| Spawner { cx: cx.to_async(), editor: cx.weak_entity() });
        match edit {
            Some(edit) => self.syntax.borrow_mut().update(&edit, text),
            None => self.syntax.borrow_mut().reset(text),
        }
        self.start();
    }

    fn styles(
        &self,
        range: &Range<usize>,
        resolver: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let styles = self.syntax.borrow_mut().styles(range, resolver);
        self.start();
        styles
    }

    /// Folding is off in triad's editors.
    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::base::input::Point;
    use gpui_kit::component::highlighter::{HighlightTheme, SyntaxHighlighter};
    use merge_syntax::language::Language;

    use super::*;
    use std::fmt::Write as _;

    const DEMO: &str = include_str!("../../../fixtures/demo/base.txt");

    fn rust() -> Arc<LazyGrammar> {
        Arc::new(LazyGrammar::new(Language::Rust))
    }

    /// An edit that says nothing of the text, as an editor's first update may.
    fn any_edit() -> InputEdit {
        InputEdit {
            start_byte: 0,
            old_end_byte: 0,
            new_end_byte: 0,
            start_position: Point::new(0, 0),
            old_end_position: Point::new(0, 0),
            new_end_position: Point::new(0, 0),
        }
    }

    /// The cut that is wanted, run and landed.
    /// The cut and the checks of the cuts run and landed.
    fn finish_cut(syntax: &mut EditorSyntax) {
        while let Some(cut) = syntax.take_cut() {
            let (starts, count) = cut.run();
            syntax.cut_landed(cut.version, starts, count);
        }
        while let Some(check) = syntax.take_check() {
            let checked = check.run();
            syntax.check_landed(checked);
        }
    }

    fn opened(text: &str) -> EditorSyntax {
        let mut syntax = cut_unchecked(text);
        finish_cut(&mut syntax);
        syntax
    }

    /// `text`, its cut landed and no check run.
    fn cut_unchecked(text: &str) -> EditorSyntax {
        let mut syntax = EditorSyntax::new(rust());
        syntax.update(&any_edit(), &Rope::from_str(text));
        let cut = syntax.take_cut().expect("the first text cuts");
        let (starts, count) = cut.run();
        syntax.cut_landed(cut.version, starts, count);
        syntax
    }

    /// Every chunk queued, parsed and landed, as styles over each line ask, after the cut
    /// and the checks. Returns the parses run.
    fn parse_all(syntax: &mut EditorSyntax) -> usize {
        finish_cut(syntax);
        parse_chunks(syntax)
    }

    /// Every chunk queued, parsed and landed, as styles over each line ask, with no check
    /// run. Returns the parses run.
    fn parse_chunks(syntax: &mut EditorSyntax) -> usize {
        let theme = HighlightTheme::default_light();
        let mut parses = 0;
        for row in 0..syntax.text.lines_len() {
            let start = syntax.text.line_start_offset(row);
            syntax.styles(&(start..start), &*theme);
            while let Some(parse) = syntax.next_parse() {
                syntax.landed(parse.id, parse.run());
                parses += 1;
            }
        }
        parses
    }

    /// `s` inserted at the start of row `row` of `old`: the edit and the text after it.
    fn insert(old: &Rope, row: usize, s: &str) -> (InputEdit, Rope) {
        let at = old.line_start_offset(row);
        replace(old, at..at, s)
    }

    /// Bytes `bytes` of `old` replaced with `s`: the edit and the text after it.
    fn replace(old: &Rope, bytes: Range<usize>, s: &str) -> (InputEdit, Rope) {
        let mut new = old.clone();
        new.replace(bytes.clone(), s);
        let edit = InputEdit {
            start_byte: bytes.start,
            old_end_byte: bytes.end,
            new_end_byte: bytes.start + s.len(),
            start_position: old.offset_to_point(bytes.start),
            old_end_position: old.offset_to_point(bytes.end),
            new_end_position: new.offset_to_point(bytes.start + s.len()),
        };
        (edit, new)
    }

    /// The style of each byte of `length`.
    fn per_byte(length: usize, styles: &[(Range<usize>, HighlightStyle)]) -> Vec<HighlightStyle> {
        let mut bytes = vec![HighlightStyle::default(); length];
        for (range, style) in styles {
            bytes[range.clone()].fill(*style);
        }
        bytes
    }

    /// The first line where `syntax`'s styles differ from gpui-component's highlighter over
    /// the whole text.
    fn first_difference(syntax: &mut EditorSyntax) -> Option<String> {
        let theme = HighlightTheme::default_light();
        let text = syntax.text.clone();
        let mut editor = SyntaxHighlighter::new("rust");
        editor.update(None, &text, None);
        let whole = 0..text.len();
        let ours = per_byte(whole.end, &syntax.styles(&whole, &*theme));
        let theirs = per_byte(whole.end, &editor.styles(&whole, &*theme));
        (0..text.lines_len()).find_map(|row| {
            let start = text.line_start_offset(row);
            let end = start + text.slice_line(row).len();
            (ours[start..end] != theirs[start..end])
                .then(|| format!("line {row}: {:?}", text.slice_line(row).to_string()))
        })
    }

    #[test]
    fn the_styles_match_the_editors_highlighter_over_two_chunks() {
        crate::syntax::register_queries();
        let mut syntax = opened(&DEMO.repeat(3));
        assert_eq!(parse_all(&mut syntax), 2, "2 940 lines cut once");
        assert_eq!(first_difference(&mut syntax), None);
    }

    #[test]
    fn before_its_chunk_lands_a_range_is_one_plain_run() {
        let theme = HighlightTheme::default_light();
        let mut syntax = opened("fn a() {}\n");
        assert_eq!(syntax.styles(&(0..9), &*theme), [(0..9, HighlightStyle::default())]);
        assert_eq!(syntax.pending(), 1);
        parse_all(&mut syntax);
        let styles = syntax.styles(&(0..9), &*theme);
        assert_eq!(styles.first().map(|(range, _)| range.clone()), Some(0..2));
        assert_eq!(styles.last().map(|(range, _)| range.end), Some(9));
        assert!(styles.windows(2).all(|pair| pair[0].0.end == pair[1].0.start));
    }

    #[test]
    fn an_edit_keeps_the_old_colours_until_its_chunk_parses_again() {
        let theme = HighlightTheme::default_light();
        let mut syntax = opened(DEMO);
        parse_all(&mut syntax);
        let old = syntax.text.clone();
        let line = |text: &Rope, row: usize| {
            let start = text.line_start_offset(row);
            start..start + text.slice_line(row).len()
        };
        let row12 = line(&old, 12);
        let before: Vec<_> = syntax
            .styles(&row12, &*theme)
            .into_iter()
            .map(|(range, style)| (range.start - row12.start..range.end - row12.start, style))
            .collect();
        assert!(
            before.iter().any(|(_, style)| *style != HighlightStyle::default()),
            "line 12 is coloured"
        );
        let (edit, new) = insert(&old, 11, "/* x\n*/\n");
        syntax.update(&edit, &new);
        // The edit's lines, 11 to 13 now, have no colours yet. Old line 12,
        // `use crate::text::Text;`, is now line 14, its colours kept.
        let row14 = line(&new, 14);
        let kept: Vec<_> = syntax
            .styles(&row14, &*theme)
            .into_iter()
            .map(|(range, style)| (range.start - row14.start..range.end - row14.start, style))
            .collect();
        assert_eq!(kept, before);
        assert_eq!(
            syntax.styles(&line(&new, 13), &*theme),
            [(line(&new, 13), HighlightStyle::default())]
        );
        assert_eq!(parse_all(&mut syntax), 1, "only the edited chunk parses again");
        assert_eq!(first_difference(&mut syntax), None);
    }

    #[test]
    fn a_comment_across_a_cut_matches_the_editors_highlighter() {
        crate::syntax::register_queries();
        // A block comment over lines 1998..2002. Line 2000 starts at column 0 after a blank
        // line, so the cut falls before it, inside the comment.
        let head = "fn a() {}\n".repeat(CHUNK_LINES - 2);
        let mut syntax = opened(&format!("{head}/* one\n\ntwo - three\n*/\nfn b() {{}}\n"));
        assert_eq!(parse_all(&mut syntax), 1, "the cut inside the comment goes");
        assert_eq!(first_difference(&mut syntax), None);
    }

    #[test]
    fn checks_that_land_after_an_edit_each_time_still_join_a_comment_across_a_cut() {
        crate::syntax::register_queries();
        // The comment over lines 1998..2002 of `a_comment_across_a_cut_…`. An edit in the
        // first chunk comes before each check lands, as when a user types without a pause.
        let head = "fn a() {}\n".repeat(CHUNK_LINES - 2);
        let mut syntax = cut_unchecked(&format!("{head}/* one\n\ntwo - three\n*/\n"));
        for _ in 0..3 {
            let check = syntax.take_check().expect("a check is due");
            let (edit, new) = insert(&syntax.text.clone(), 5, "fn x() {}\n");
            syntax.update(&edit, &new);
            let checked = check.run();
            syntax.check_landed(checked);
        }
        parse_chunks(&mut syntax);
        assert_eq!(first_difference(&mut syntax), None);
    }

    #[test]
    fn a_check_that_lands_after_an_edit_over_its_cut_keeps_the_cut_out() {
        crate::syntax::register_queries();
        // A clean cut at line 2000, after the blank line 1999. While the check runs, `/* a`
        // replaces lines 1998 and 1999. It opens a comment that `*/` on line 2001 closes, and
        // the cut is now inside the comment, on old line 2000.
        let head = "fn a() {}\n".repeat(CHUNK_LINES - 1);
        let tail = "fn b() {}\n".repeat(10);
        let mut syntax = cut_unchecked(&format!("{head}\nfn c() {{}}\nd */\n{tail}"));
        let check = syntax.take_check().expect("a check is due");
        let old = syntax.text.clone();
        let lines = old.line_start_offset(CHUNK_LINES - 2)..old.line_start_offset(CHUNK_LINES);
        let (edit, new) = replace(&old, lines, "/* a\n");
        syntax.update(&edit, &new);
        let checked = check.run();
        assert!(checked.starts.contains(&CHUNK_LINES), "the check keeps the clean cut");
        syntax.check_landed(checked);
        parse_chunks(&mut syntax);
        assert_eq!(first_difference(&mut syntax), None);
    }

    /// The styles of row `row`, from its start to its end.
    fn row_styles(syntax: &mut EditorSyntax, row: usize) -> Vec<(Range<usize>, HighlightStyle)> {
        let theme = HighlightTheme::default_light();
        let start = syntax.text.line_start_offset(row);
        let end = start + syntax.text.slice_line(row).len();
        let styles = syntax.styles(&(start..end), &*theme);
        styles
            .into_iter()
            .map(|(bytes, style)| (bytes.start - start..bytes.end - start, style))
            .collect()
    }

    #[test]
    fn the_check_stops_where_the_unproven_text_reaches_the_budget() {
        crate::syntax::register_queries();
        // Five chunks, each with a parse error on its first line and a third of the budget
        // in comments, and a blank last line. The unproven text reaches the budget at the
        // cut at line 6000. The last chunk opens a comment, and the cut at line 10000 falls
        // inside it.
        let comment = format!("// {}\n", "x".repeat(180));
        let chunk =
            |end: &str| format!("      0  fn f() {{}}\n{}{end}", comment.repeat(CHUNK_LINES - 3));
        assert!(comment.len() * (CHUNK_LINES - 3) > syntax::UNPROVEN_BYTES / 3);
        let source = format!(
            "{}{}*/\nfn a() {{}}\n",
            chunk(&format!("{comment}\n")).repeat(4),
            chunk("/*\n\n")
        );
        let mut syntax = opened(&source);
        parse_all(&mut syntax);
        let mut alone = opened("*/\nfn a() {}\n");
        parse_all(&mut alone);
        assert_eq!(row_styles(&mut syntax, 5 * CHUNK_LINES), row_styles(&mut alone, 0));
    }

    /// Rust lines with a blank line before each multiple of `CHUNK_LINES`, and a block
    /// comment across each cut of `across`: it starts three lines before the cut.
    fn comments_across(lines: usize, across: &[usize]) -> String {
        (0..lines)
            .map(|n| match n + 1 {
                after if after % CHUNK_LINES == 0 => "\n",
                _ if across.contains(&(n + 3)) => "/*\n",
                _ if across.contains(&(n + 2)) => "\n",
                _ if across.contains(&n.saturating_sub(1)) && n > 0 => "*/\n",
                _ => "fn a() {}\n",
            })
            .collect()
    }

    #[test]
    fn edits_that_split_a_joined_chunk_check_its_new_cuts() {
        crate::syntax::register_queries();
        let [first, second] = [3 * CHUNK_LINES, 4 * CHUNK_LINES];
        let mut syntax = opened(&comments_across(5 * CHUNK_LINES, &[first, second]));
        assert_eq!(
            syntax.chunks.as_ref().map(|chunks| chunks.starts().collect::<Vec<_>>()),
            Some(vec![0, CHUNK_LINES, 2 * CHUNK_LINES, 5 * CHUNK_LINES]),
            "the two cuts inside comments go; the last chunk is the empty line after the text"
        );
        parse_all(&mut syntax);
        // `//` before the first `/*` and its `*/` makes that comment two line comments. The
        // edits split the long chunk, and the comment across the second cut stays.
        for row in [first - 3, first + 1] {
            let (edit, new) = insert(&syntax.text.clone(), row, "//");
            syntax.update(&edit, &new);
        }
        parse_all(&mut syntax);
        assert_eq!(first_difference(&mut syntax), None);
    }

    #[test]
    fn an_edit_that_opens_a_comment_across_a_cut_joins_the_chunks() {
        crate::syntax::register_queries();
        // A clean cut at line 2000, after the blank line 1999. `/*` typed on line 1999 opens
        // a comment that the `*/` in the line comment on line 2001 closes.
        let head = "fn a() {}\n".repeat(CHUNK_LINES - 1);
        let mut syntax = opened(&format!("{head}\nfn d() {{}}\nfn e() {{}} // */\n"));
        assert_eq!(parse_all(&mut syntax), 2, "cut once");
        let (edit, new) = insert(&syntax.text.clone(), CHUNK_LINES - 1, "/*");
        syntax.update(&edit, &new);
        parse_all(&mut syntax);
        assert_eq!(first_difference(&mut syntax), None);
    }

    #[test]
    fn an_edit_that_closes_a_comment_before_a_cut_recolours_the_chunk_after_it() {
        crate::syntax::register_queries();
        let head = "fn a() {}\n".repeat(CHUNK_LINES - 2);
        let mut syntax = opened(&format!("{head}/* one\n\ntwo - three\n*/\nfn b() {{}}\n"));
        parse_all(&mut syntax);
        // `*/` on the blank line 1999 closes the comment before the cut at line 2000.
        let (edit, new) = insert(&syntax.text.clone(), CHUNK_LINES - 1, "*/");
        syntax.update(&edit, &new);
        parse_all(&mut syntax);
        assert_eq!(first_difference(&mut syntax), None);
    }

    #[test]
    fn an_edit_that_closes_a_comment_after_a_cut_joins_the_chunks() {
        crate::syntax::register_queries();
        // A block comment opens on line 1998 and stays open, so the cut at line 2000 stays.
        // `*/` typed on line 2003, in the second chunk, closes it.
        let head = "fn a() {}\n".repeat(CHUNK_LINES - 2);
        let tail = "fn b() {}\n".repeat(10);
        let mut syntax = opened(&format!("{head}/* one\n\ntwo - three\nfour\n\n{tail}"));
        assert_eq!(parse_all(&mut syntax), 2, "the cut stays while the comment is open");
        let (edit, new) = insert(&syntax.text.clone(), CHUNK_LINES + 3, "*/");
        syntax.update(&edit, &new);
        parse_all(&mut syntax);
        assert_eq!(first_difference(&mut syntax), None);
    }

    #[test]
    fn an_edit_that_opens_a_comment_recolours_the_lines_after_it() {
        let mut syntax = opened(DEMO);
        parse_all(&mut syntax);
        let (edit, new) = insert(&syntax.text.clone(), 5, "/*\n");
        syntax.update(&edit, &new);
        parse_all(&mut syntax);
        assert_eq!(first_difference(&mut syntax), None);
    }

    #[test]
    fn a_paste_of_many_lines_cuts_its_chunk_again() {
        let mut syntax = opened(&"fn a() {}\n".repeat(10));
        parse_all(&mut syntax);
        let pasted = (0..5000).fold(String::new(), |mut pasted, n| {
            write!(pasted, "\nfn b{n}() {{}}\n").expect("a String takes any write");
            pasted
        });
        let (edit, new) = insert(&syntax.text.clone(), 5, &pasted);
        syntax.update(&edit, &new);
        let starts = |syntax: &EditorSyntax| {
            syntax.chunks.as_ref().map(|chunks| chunks.starts().collect::<Vec<_>>())
        };
        assert_eq!(
            starts(&syntax).map(|starts| starts.len()),
            Some(1),
            "one chunk until the check"
        );
        finish_cut(&mut syntax);
        let theme = HighlightTheme::default_light();
        let far = new.line_start_offset(8000);
        syntax.styles(&(far..far), &*theme);
        let parse = syntax.next_parse().expect("the far chunk queues");
        let lines = parse.text.slice(parse.bytes.clone()).to_string().lines().count();
        assert!((CHUNK_LINES..=MAX_CHUNK_LINES).contains(&lines), "{lines} lines");
    }

    #[test]
    fn rows_that_do_not_match_the_text_cut_afresh() {
        let mut syntax = opened("fn a() {}\n");
        parse_all(&mut syntax);
        // The edit says nothing changed, but the text has four more lines.
        let new = Rope::from_str("fn a() {}\nfn b() {}\n\n// c\nlet\n");
        syntax.update(&any_edit(), &new);
        parse_all(&mut syntax);
        assert_eq!(first_difference(&mut syntax), None);
        let theme = HighlightTheme::default_light();
        let comment = new.line_start_offset(3);
        let styles = syntax.styles(&(comment..comment + 4), &*theme);
        assert_eq!(styles.len(), 1);
        assert_ne!(styles[0].1, HighlightStyle::default(), "the comment is coloured");
    }

    #[test]
    fn a_rope_cuts_as_a_text_of_the_same_lines_does() {
        let samples = [
            DEMO.repeat(3),
            "a\n\nb\n\n}\n\n</c>\n\n<d>\n  \ne\r\n\r\nf\n\n\u{e9}g\n\n".repeat(40),
            "\n".repeat(30),
            "x".repeat(5000),
            String::new(),
        ];
        for sample in &samples {
            let text = merge_core::text::Text::decode(sample.as_bytes().to_vec()).expect("decodes");
            let rope = Rope::from_str(sample);
            for chunk_lines in [1, 3, 7, 64, CHUNK_LINES] {
                assert_eq!(
                    cut(&rope, 0..text.line_count(), chunk_lines),
                    syntax::chunk_starts(&text, chunk_lines),
                    "{} lines, chunks of {chunk_lines}",
                    text.line_count()
                );
            }
        }
    }

    #[test]
    fn a_cut_of_some_lines_reads_only_them() {
        let sample = "a\n\nb\n\nc\n\nd\n\ne\n";
        let rope = Rope::from_str(sample);
        let text = merge_core::text::Text::decode(sample.as_bytes().to_vec()).expect("decodes");
        // Chunks of 2 over lines 2..9: from 2, line 4 (`c`) is top-level, then 6, then 8.
        assert_eq!(cut(&rope, 2..9, 2), [2, 4, 6, 8]);
        assert_eq!(
            cut(&rope, 2..9, 2),
            syntax::cut(2..9, 2, (3..9).map(|n| n % 2 == 0)),
            "every even line after a blank one is top-level"
        );
        assert_eq!(cut(&rope, 0..text.line_count(), 2), syntax::chunk_starts(&text, 2));
        assert_eq!(cut(&rope, 5..5, 2), [0; 0]);
    }

    #[test]
    fn a_cut_of_an_older_text_is_dropped_and_the_text_cuts_again() {
        let mut syntax = EditorSyntax::new(rust());
        let first = Rope::from_str("fn a() {}\n");
        syntax.update(&any_edit(), &first);
        let stale = syntax.take_cut().expect("the first text cuts");
        assert!(syntax.take_cut().is_none(), "one cut at a time");
        let (edit, second) = insert(&first, 1, "// b\n");
        syntax.update(&edit, &second);
        let (starts, count) = stale.run();
        syntax.cut_landed(stale.version, starts, count);
        let theme = HighlightTheme::default_light();
        assert_eq!(
            syntax.styles(&(0..second.len()), &*theme),
            [(0..second.len(), HighlightStyle::default())],
            "no chunks from the older text"
        );
        assert_eq!(syntax.pending(), 0, "nothing queues without chunks");
        let again = syntax.take_cut().expect("the newer text cuts");
        assert_eq!(again.text.to_string(), second.to_string());
        let (starts, count) = again.run();
        syntax.cut_landed(again.version, starts, count);
        parse_all(&mut syntax);
        assert_eq!(first_difference(&mut syntax), None);
    }
}
