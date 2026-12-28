//! The language each editor highlights its text as (`docs/DESIGN.md` §F5), and the
//! inputs' capture spans that colour the top panes (§4).

use std::ops::Range;

use std::sync::{Arc, OnceLock};

use gpui_kit::HighlightStyle;
use gpui_kit::base::input::InputHighlighterFactory;
use gpui_kit::component::highlighter::{GrammarConfig, HighlightTheme, LanguageRegistry};
use merge_core::merge3::Source;
use merge_core::text::Text;
use merge_syntax::language::Language;
use merge_syntax::syntax::{self, Grammar, LineSpans, SharedCheck};
use merge_view::chunks::{ChunkId, ChunkedSpans, Limits};

use crate::window::Syntax;

/// The language name of an editor that highlights nothing.
const PLAIN: &str = "plain";

/// The name gpui-component's language registry knows `language`'s grammar by.
pub(crate) const fn registry_name(language: Language) -> &'static str {
    match language {
        Language::Rust => "rust",
        Language::Go => "go",
        Language::CSharp => "csharp",
        Language::Python => "python",
        Language::Swift => "swift",
        Language::Html => "html",
        Language::JavaScript => "javascript",
        Language::TypeScript => "typescript",
        Language::Tsx => "tsx",
        Language::Json => "json",
        Language::Css => "css",
        Language::C => "c",
        Language::Cpp => "cpp",
        Language::Toml => "toml",
        Language::Yaml => "yaml",
        Language::Java => "java",
        Language::Kotlin => "kotlin",
        Language::Markdown => "markdown",
        Language::Bash => "bash",
        Language::Zig => "zig",
    }
}

/// The name an editor of `language`'s text is created with.
pub(crate) fn editor_language(language: Option<Language>) -> &'static str {
    language.map_or(PLAIN, registry_name)
}

/// A window's syntax colours: the language its file names give and whether the colours show
/// (spec §6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Colouring {
    language: Option<Language>,
    shown: Syntax,
}

impl Colouring {
    pub(crate) const fn new(language: Option<Language>, shown: Syntax) -> Self {
        Self { language, shown }
    }

    /// The language the panes colour by; none while the colours are off.
    pub(crate) fn language(self) -> Option<Language> {
        self.language.filter(|_| self.shown == Syntax::Highlighted)
    }

    /// Whether the colours are on, whether or not a language was found.
    pub(crate) fn shown(self) -> bool {
        self.shown == Syntax::Highlighted
    }

    /// The language the file names give, whether or not the colours show.
    pub(crate) const fn detected(self) -> Option<Language> {
        self.language
    }

    /// The name an editor takes: the language while the colours show, plain otherwise.
    pub(crate) fn editor_language(self) -> &'static str {
        editor_language(self.language())
    }

    /// The editors' chunked highlighter, of the language the file names give whether or not
    /// the colours show; none without a language. Its grammar builds off the UI thread, at
    /// the first parse.
    pub(crate) fn editor_factory(self) -> Option<InputHighlighterFactory> {
        let language = self.language?;
        let grammar = Arc::new(LazyGrammar::new(language));
        Some(crate::editor_syntax::factory(registry_name(language), grammar))
    }

    /// The syntax styles of `source`'s line `line` in `inputs` that touch `part` of it; none
    /// while the colours are off.
    pub(crate) fn line(
        self,
        inputs: &InputSyntax,
        source: Source,
        line: usize,
        part: &Range<usize>,
        theme: &HighlightTheme,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        if self.language().is_some() { inputs.line(source, line, part, theme) } else { Vec::new() }
    }

    /// Turn the colours off when on, on when off.
    pub(crate) const fn toggle(&mut self) {
        self.shown = match self.shown {
            Syntax::Highlighted => Syntax::Plain,
            Syntax::Plain => Syntax::Highlighted,
        };
    }
}

/// Register the queries shared by triad's panes and the editors. gpui-component ships
/// the same C# and Swift queries. Its C++ query holds only the lines C++ adds to C's. TSX
/// takes TypeScript's whole query and injections (`docs/DESIGN.md` §F2).
pub(crate) fn register_queries() {
    let registry = LanguageRegistry::singleton();
    for language in Language::ALL {
        let Some(highlights) = language.highlight_query() else {
            continue;
        };
        let name = registry_name(language);
        registry.register(
            name,
            &GrammarConfig::new(name, language.grammar(), Vec::new(), &highlights, "", ""),
        );
    }
    let tsx = registry_name(Language::Tsx);
    let typescript = registry.language(registry_name(Language::TypeScript));
    if let (Some(config), Some(typescript)) = (registry.language(tsx), typescript) {
        let config = GrammarConfig {
            highlights: typescript.highlights,
            injections: typescript.injections,
            ..config
        };
        registry.register(tsx, &config);
    } else {
        tracing::error!("the TSX or TypeScript grammar is not built in; TSX shows plain");
    }
}

/// A language's grammar is missing.
#[derive(Debug, thiserror::Error)]
pub(crate) enum GrammarError {
    #[error("no grammar for {0} is built in")]
    Missing(&'static str),
    #[error("the grammar for {name} does not load")]
    Load {
        name: &'static str,
        #[source]
        source: syntax::GrammarError,
    },
}

/// `language`'s grammar and highlight query, as the editors' highlighter has them, with the
/// grammars of the other languages its injections name. When an injection takes its
/// language from the text, as a Markdown fence does, every built-in grammar is injected, and
/// names resolve as the editors' registry resolves them. As in the editors, an injected
/// grammar's own injections do not run, and a language that is not built in shows plain.
pub(crate) fn grammar(language: Language) -> Result<Arc<Grammar>, GrammarError> {
    let name = registry_name(language);
    let registry = LanguageRegistry::singleton();
    let config = registry.language(name).ok_or(GrammarError::Missing(name))?;
    let host = language.grammar();
    // The editors' query runs the locals patterns before the highlights, so a node's
    // unstyled local capture wins over its highlight. Injected layers take highlights alone.
    let highlights = [config.locals.as_ref(), config.highlights.as_ref()].concat();
    let mut grammar = Grammar::new(host, name, &highlights, &config.injections)
        .map_err(|source| GrammarError::Load { name, source })?;
    let others: Vec<Box<str>> = grammar.injected_languages().map(Box::from).collect();
    for other in &others {
        let Some(injected) = injected_grammar(other) else {
            continue;
        };
        if let Err(error) = grammar.inject(other, Arc::new(injected)) {
            // The host's own captures do not depend on it.
            tracing::warn!(%error, language = &**other, host = name, "an injected grammar does not fit; its injections show plain");
        }
    }
    if grammar.names_languages() {
        // Any language may be named, so each builds the first time a parse meets it, off
        // the UI thread: building them all costs about 200 ms.
        grammar.set_resolver(resolve_name);
        let unnamed = Language::ALL
            .into_iter()
            .map(registry_name)
            .filter(|&other| other != name && !others.iter().any(|known| &**known == other));
        for other in unnamed {
            if let Err(error) = grammar.inject_lazy(other, injected_grammar) {
                tracing::warn!(%error, language = other, host = name, "an injected grammar does not fit; its injections show plain");
            }
        }
    }
    Ok(Arc::new(grammar))
}

/// The grammar the editors inject for `name`, with its highlight query alone; none when it
/// is not built in or does not load.
fn injected_grammar(name: &str) -> Option<Grammar> {
    let config = LanguageRegistry::singleton().language(name)?;
    Grammar::new(config.language?, name, &config.highlights, "")
        .inspect_err(|error| {
            tracing::warn!(%error, language = name, "an injected grammar does not load; its injections show plain");
        })
        .ok()
}

/// The built-in grammar a language name in the text names, as the editors' registry
/// resolves it: by its own name, else by an alias such as `rs` or `py`.
fn resolve_name(name: &str) -> Option<&'static str> {
    let config = LanguageRegistry::singleton().language(name)?;
    Language::ALL.into_iter().map(registry_name).find(|&known| *known == *config.name)
}

/// One input's text and its spans, parsed a chunk at a time as its rows show.
struct Input {
    source: Source,
    text: Text,
    /// The check of the cuts.
    check: SharedCheck,
    /// None until the cut lands.
    chunks: Option<ChunkedSpans>,
    stage: Stage,
}

/// How far an input's cut has come. Each step runs off the UI thread.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Uncut,
    Cutting,
    /// The chunks colour, and the check of the cuts is due.
    Cut,
    Checking,
    Checked,
}

/// The grammar of a language, built at its first use. That use runs off the UI thread.
pub(crate) struct LazyGrammar {
    language: Language,
    built: OnceLock<Option<Arc<Grammar>>>,
}

impl LazyGrammar {
    pub(crate) const fn new(language: Language) -> Self {
        Self { language, built: OnceLock::new() }
    }

    /// The grammar, built now if it is not yet. Slow the first time. None when it does not
    /// build: the text shows plain.
    pub(crate) fn get(&self) -> Option<Arc<Grammar>> {
        self.built
            .get_or_init(|| {
                grammar(self.language)
                    .inspect_err(|error| tracing::warn!(%error, "the editors show plain"))
                    .ok()
            })
            .clone()
    }

    /// The grammar when it is built.
    pub(crate) fn built(&self) -> Option<&Grammar> {
        self.built.get()?.as_deref()
    }
}

/// The inputs' syntax: each input's spans, chunk by chunk, and the grammar they index.
pub(crate) struct InputSyntax {
    /// None until the grammar lands, and when it fails.
    grammar: Option<Arc<Grammar>>,
    /// The language whose grammar to build off the UI thread, until the build starts.
    wanted: Option<Language>,
    building: bool,
    inputs: Vec<Input>,
    chunk_lines: usize,
    limits: Limits,
}

impl Default for InputSyntax {
    /// No grammar: every line shows plain.
    fn default() -> Self {
        Self {
            grammar: None,
            wanted: None,
            building: false,
            inputs: Vec::new(),
            chunk_lines: syntax::CHUNK_LINES,
            limits: Limits::DEFAULT,
        }
    }
}

/// The parse of one chunk of one input, to run off the UI thread.
pub(crate) struct ChunkParse {
    pub(crate) source: Source,
    pub(crate) chunk: ChunkId,
    grammar: Arc<Grammar>,
    text: Text,
    lines: Range<usize>,
}

impl ChunkParse {
    /// The chunk's spans. Slow, so it runs off the UI thread.
    pub(crate) fn run(&self) -> LineSpans {
        syntax::highlight_lines(&self.grammar, &self.text, self.lines.clone())
    }
}

/// One step of the cut of one input, to run off the UI thread: the cut into chunks, then
/// the check of the cuts (`SharedCheck::get_until`).
pub(crate) struct CutStep {
    pub(crate) source: Source,
    text: Text,
    step: Step,
}

enum Step {
    /// The cut into chunks of about this many lines.
    Cut(usize),
    /// The check of the chunks.
    Check(Arc<Grammar>, SharedCheck),
}

/// What a [`CutStep`] gives.
pub(crate) enum CutLanded {
    /// The first line of each chunk.
    Starts(Vec<usize>),
    /// The first line of each chunk, without the cuts that fall inside a node.
    Checked(Vec<usize>),
}

impl CutStep {
    /// The step's result. The check parses the input one time, to its end or to the cut
    /// where the unproven text reaches [`syntax::UNPROVEN_BYTES`]. The cuts after that cut
    /// stay unchecked.
    pub(crate) fn run(&self) -> CutLanded {
        match &self.step {
            Step::Cut(chunk_lines) => {
                CutLanded::Starts(syntax::chunk_starts(&self.text, *chunk_lines))
            }
            Step::Check(grammar, check) => {
                CutLanded::Checked(check.get_until(grammar, usize::MAX).starts)
            }
        }
    }
}

impl InputSyntax {
    /// `inputs` under `grammar`, a grammar built before, to cut into chunks of about
    /// `chunk_lines` lines, none cut or parsed. Texts share their content, so a clone is O(1).
    #[cfg(test)]
    pub(crate) fn new<'a>(
        grammar: Arc<Grammar>,
        inputs: impl IntoIterator<Item = (Source, &'a Text)>,
        chunk_lines: usize,
        limits: Limits,
    ) -> Self {
        let inputs = inputs
            .into_iter()
            .map(|(source, text)| Input {
                source,
                text: text.clone(),
                check: SharedCheck::new(text.clone(), chunk_lines),
                chunks: None,
                stage: Stage::Uncut,
            })
            .collect();
        Self { grammar: Some(grammar), wanted: None, building: false, inputs, chunk_lines, limits }
    }

    /// `inputs` as [`InputSyntax::new`] takes them, under the grammar of `language`, which
    /// builds off the UI thread ([`InputSyntax::take_grammar`]). Lines show plain until it
    /// lands.
    pub(crate) fn building<'a>(
        language: Language,
        inputs: impl IntoIterator<Item = (Source, &'a Text)>,
        chunk_lines: usize,
        limits: Limits,
    ) -> Self {
        let inputs = inputs
            .into_iter()
            .map(|(source, text)| Input {
                source,
                text: text.clone(),
                check: SharedCheck::new(text.clone(), chunk_lines),
                chunks: None,
                stage: Stage::Uncut,
            })
            .collect();
        Self { grammar: None, wanted: Some(language), building: false, inputs, chunk_lines, limits }
    }

    /// The language whose grammar to build now, the first time it is asked.
    pub(crate) fn take_grammar(&mut self) -> Option<Language> {
        let language = self.wanted.take()?;
        self.building = true;
        Some(language)
    }

    /// The grammar build has landed. When it failed, every line shows plain.
    pub(crate) fn grammar_landed(&mut self, grammar: Result<Arc<Grammar>, GrammarError>) {
        self.building = false;
        match grammar {
            Ok(grammar) => self.grammar = Some(grammar),
            Err(error) => tracing::warn!(%error, "the top panes show plain"),
        }
    }

    fn input(&self, source: Source) -> Option<&Input> {
        self.inputs.iter().find(|input| input.source == source)
    }

    fn input_mut(&mut self, source: Source) -> Option<&mut Input> {
        self.inputs.iter_mut().find(|input| input.source == source)
    }

    /// `source`'s line `line` shows; its chunk queues unless it is parsed.
    pub(crate) fn want(&mut self, source: Source, line: usize) {
        if let Some(chunks) = self.input_mut(source).and_then(|input| input.chunks.as_mut()) {
            chunks.want(line);
        }
    }

    /// A queued chunk to parse now, the inputs in order, while each has a parse free.
    pub(crate) fn next_parse(&mut self) -> Option<ChunkParse> {
        let grammar = self.grammar.as_ref()?;
        self.inputs.iter_mut().find_map(|input| {
            let (chunk, lines) = input.chunks.as_mut()?.next_parse()?;
            Some(ChunkParse {
                source: input.source,
                chunk,
                grammar: Arc::clone(grammar),
                text: input.text.clone(),
                lines,
            })
        })
    }

    /// The next step of the cut of each input that has one due and none running. An input
    /// draws plain until its cut lands, and colours before the check of its cuts lands.
    pub(crate) fn take_cut_steps(&mut self) -> Vec<CutStep> {
        let grammar = &self.grammar;
        self.inputs
            .iter_mut()
            .filter_map(|input| {
                let step = match (input.stage, &input.chunks) {
                    (Stage::Uncut, _) => {
                        input.stage = Stage::Cutting;
                        Step::Cut(self.chunk_lines)
                    }
                    (Stage::Cut, Some(_)) => {
                        let grammar = Arc::clone(grammar.as_ref()?);
                        input.stage = Stage::Checking;
                        Step::Check(grammar, input.check.clone())
                    }
                    _ => return None,
                };
                Some(CutStep { source: input.source, text: input.text.clone(), step })
            })
            .collect()
    }

    /// A step of the cut of `source` has landed.
    pub(crate) fn cut_landed(&mut self, source: Source, landed: CutLanded) {
        let (count, limits) =
            (self.input(source).map(|input| input.text.line_count()), self.limits);
        let Some(input) = self.input_mut(source) else {
            return;
        };
        match landed {
            CutLanded::Starts(starts) => {
                let single = starts.len() <= 1;
                input.chunks = count.map(|count| ChunkedSpans::new(starts, count, limits));
                input.stage = if single { Stage::Checked } else { Stage::Cut };
            }
            CutLanded::Checked(starts) => {
                if let (Some(chunks), Some(count)) = (&mut input.chunks, count) {
                    chunks.recut(0..count, &starts);
                }
                input.stage = Stage::Checked;
            }
        }
    }

    /// Chunk `chunk` of `source` has landed with its spans, or failed with none.
    pub(crate) fn landed(&mut self, source: Source, chunk: ChunkId, spans: Option<LineSpans>) {
        if let Some(chunks) = self.input_mut(source).and_then(|input| input.chunks.as_mut()) {
            chunks.landed(chunk, spans);
        }
    }

    /// Chunks queued or parsing over every input, and one for each input whose cut has not
    /// landed. A queued chunk waits for the grammar.
    pub(crate) fn pending(&self) -> usize {
        self.inputs.iter().map(|input| input.chunks.as_ref().map_or(1, ChunkedSpans::pending)).sum()
    }

    /// The syntax styles of `source`'s line `line` that touch `part` of it, without its
    /// terminator, in byte ranges of the line. Empty until its chunk lands; a capture the theme does not style has
    /// none.
    pub(crate) fn line(
        &self,
        source: Source,
        line: usize,
        part: &Range<usize>,
        theme: &HighlightTheme,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let (Some(grammar), Some(input)) = (&self.grammar, self.input(source)) else {
            return Vec::new();
        };
        let Some(spans) = input.chunks.as_ref().and_then(|chunks| chunks.line(line)) else {
            return Vec::new();
        };
        let first = spans.partition_point(|span| span.range().end <= part.start);
        spans[first..]
            .iter()
            .take_while(|span| span.range().start < part.end)
            .filter_map(|span| {
                let style = span
                    .captures()
                    .filter_map(|capture| theme.style.syntax.style(grammar.capture_name(capture)?))
                    .reduce(HighlightStyle::highlight)?;
                Some((span.range(), style))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    /// Every byte of a line.
    const ANY_BYTES: Range<usize> = 0..usize::MAX;
    use gpui_kit::component::highlighter::SyntaxHighlighter;
    use gpui_kit::component::input::Rope;
    use merge_core::testing::text;

    use std::path::Path;

    use super::*;

    const RUST: &str = "fn a() {} // c\r\n// c\n\nlet\n";

    fn style(theme: &HighlightTheme, capture: &str) -> HighlightStyle {
        theme.style.syntax.style(capture).expect("the theme styles the capture")
    }

    /// Each step of each input's cut run and landed.
    fn finish_cuts(syntax: &mut InputSyntax) {
        loop {
            let steps = syntax.take_cut_steps();
            if steps.is_empty() {
                return;
            }
            for step in steps {
                syntax.cut_landed(step.source, step.run());
            }
        }
    }

    /// Every chunk of every input queued, parsed and landed, as rows on every line ask.
    fn parse_all(syntax: &mut InputSyntax, inputs: &[(Source, &Text)]) {
        finish_cuts(syntax);
        for &(source, text) in inputs {
            for line in 0..text.line_count() {
                syntax.want(source, line);
                while let Some(parse) = syntax.next_parse() {
                    syntax.landed(parse.source, parse.chunk, Some(parse.run()));
                }
            }
        }
    }

    /// Enough to hold every chunk of a test.
    const ALL: Limits = Limits { cached: usize::MAX, in_flight: 1 };

    fn chunked(language: Language, source: Source, text: &Text, chunk_lines: usize) -> InputSyntax {
        let grammar = grammar(language).expect("the grammar is built in");
        let mut syntax = InputSyntax::new(grammar, [(source, text)], chunk_lines, ALL);
        parse_all(&mut syntax, &[(source, text)]);
        syntax
    }

    fn parsed(source: Source, s: &str) -> (InputSyntax, Text) {
        let text = text(s);
        let syntax = chunked(Language::Rust, source, &text, syntax::CHUNK_LINES);
        (syntax, text)
    }

    /// Five chunks of two lines, each with a parse error and a third of
    /// [`syntax::UNPROVEN_BYTES`], then a comment across the cut at line 12. The unproven
    /// text reaches the budget at the cut at line 6.
    fn broken_then_comment() -> String {
        let broken =
            format!("      0  fn f() {{}}\n// {}\n", "x".repeat(syntax::UNPROVEN_BYTES / 3));
        format!("{}/*\n\n*/\nfn a() {{}}\n", broken.repeat(5))
    }

    #[test]
    fn the_colours_stop_the_check_of_the_cuts_where_the_unproven_text_reaches_the_budget() {
        let theme = HighlightTheme::default_light();
        let text = text(&broken_then_comment());
        let source = Source::Side(0);
        let syntax = chunked(Language::Rust, source, &text, 2);
        // The cut at line 12 stays unchecked, so its chunk parses alone.
        let (alone, _) = parsed(source, "*/\nfn a() {}\n");
        assert_eq!(
            syntax.line(source, 12, &ANY_BYTES, &theme),
            alone.line(source, 0, &ANY_BYTES, &theme)
        );
        assert_ne!(
            syntax.line(source, 12, &ANY_BYTES, &theme),
            [(0..2, style(&theme, "comment"))],
            "a check to the end joins the comment"
        );
    }

    #[test]
    fn a_line_takes_its_captures_styles_in_line_bytes() {
        let theme = HighlightTheme::default_light();
        let (syntax, _) = parsed(Source::Side(0), RUST);
        let first = syntax.line(Source::Side(0), 0, &ANY_BYTES, &theme);
        assert_eq!(first.first(), Some(&(0..2, style(&theme, "keyword"))));
        assert_eq!(first.last().map(|(range, _)| range.end), Some(14), "no CRLF");
        assert_eq!(
            syntax.line(Source::Side(0), 1, &ANY_BYTES, &theme),
            [(0..4, style(&theme, "comment"))]
        );
    }

    #[test]
    fn an_empty_line_has_no_styles() {
        let theme = HighlightTheme::default_light();
        let (syntax, _) = parsed(Source::Side(0), RUST);
        assert_eq!(syntax.line(Source::Side(0), 2, &ANY_BYTES, &theme), []);
    }

    #[test]
    fn an_input_without_a_parse_has_no_styles() {
        let theme = HighlightTheme::default_light();
        let (syntax, _) = parsed(Source::Side(0), RUST);
        assert_eq!(syntax.line(Source::Side(1), 0, &ANY_BYTES, &theme), []);
        assert_eq!(syntax.line(Source::Base(0), 0, &ANY_BYTES, &theme), []);
    }

    #[test]
    fn a_line_has_no_styles_until_its_chunk_lands_and_only_its_input_takes_them() {
        let theme = HighlightTheme::default_light();
        let (left, right) = (text(RUST), text("// c\n"));
        let grammar = grammar(Language::Rust).expect("Rust is built in");
        let inputs = [(Source::Side(0), &left), (Source::Side(1), &right)];
        let mut syntax = InputSyntax::new(grammar, inputs, syntax::CHUNK_LINES, ALL);
        syntax.want(Source::Side(1), 0);
        assert!(syntax.next_parse().is_none(), "nothing parses before the cut lands");
        finish_cuts(&mut syntax);
        assert_eq!(syntax.line(Source::Side(1), 0, &ANY_BYTES, &theme), []);
        syntax.want(Source::Side(1), 0);
        let parse = syntax.next_parse().expect("the right's chunk is queued");
        assert_eq!(parse.source, Source::Side(1));
        assert!(syntax.next_parse().is_none(), "the left is not on screen");
        assert_eq!(syntax.pending(), 1);
        syntax.landed(parse.source, parse.chunk, Some(parse.run()));
        assert_eq!(syntax.pending(), 0);
        assert_eq!(
            syntax.line(Source::Side(1), 0, &ANY_BYTES, &theme),
            [(0..4, style(&theme, "comment"))]
        );
        assert_eq!(
            syntax.line(Source::Side(0), 1, &ANY_BYTES, &theme),
            [],
            "the left's line 1 is a comment, unparsed"
        );
    }

    #[test]
    fn a_comment_across_a_cut_colours_as_a_comment() {
        // Four-line chunks cut before line 4, inside the block comment over lines 2..6.
        let theme = HighlightTheme::default_light();
        let left = text("fn a() {}\n\n/* one\n\ntwo - three\n*/\nfn b() {}\n");
        let grammar = grammar(Language::Rust).expect("Rust is built in");
        let mut syntax = InputSyntax::new(grammar, [(Source::Side(0), &left)], 4, ALL);
        finish_cuts(&mut syntax);
        syntax.want(Source::Side(0), 4);
        while let Some(parse) = syntax.next_parse() {
            syntax.landed(parse.source, parse.chunk, Some(parse.run()));
        }
        assert_eq!(
            syntax.line(Source::Side(0), 4, &ANY_BYTES, &theme),
            [(0..11, style(&theme, "comment"))]
        );
    }

    #[test]
    fn a_failed_chunk_shows_plain() {
        let theme = HighlightTheme::default_light();
        let left = text(RUST);
        let grammar = grammar(Language::Rust).expect("Rust is built in");
        let mut syntax =
            InputSyntax::new(grammar, [(Source::Side(0), &left)], syntax::CHUNK_LINES, ALL);
        finish_cuts(&mut syntax);
        syntax.want(Source::Side(0), 0);
        let parse = syntax.next_parse().expect("queued");
        syntax.landed(parse.source, parse.chunk, None);
        assert_eq!(syntax.line(Source::Side(0), 0, &ANY_BYTES, &theme), []);
        assert_eq!(syntax.pending(), 0);
        syntax.want(Source::Side(0), 0);
        assert!(syntax.next_parse().is_none(), "a failed chunk does not parse again");
    }

    /// A line's style at each byte: what a row draws, however it splits the runs.
    fn per_byte(length: usize, styles: &[(Range<usize>, HighlightStyle)]) -> Vec<HighlightStyle> {
        let mut bytes = vec![HighlightStyle::default(); length];
        for (range, style) in styles {
            bytes[range.clone()].fill(*style);
        }
        bytes
    }

    const LANGUAGES: [Language; 20] = [
        Language::Rust,
        Language::Go,
        Language::CSharp,
        Language::Python,
        Language::Swift,
        Language::Html,
        Language::JavaScript,
        Language::TypeScript,
        Language::Tsx,
        Language::Json,
        Language::Yaml,
        Language::Toml,
        Language::Css,
        Language::C,
        Language::Cpp,
        Language::Java,
        Language::Kotlin,
        Language::Markdown,
        Language::Bash,
        Language::Zig,
    ];
    /// Chunks that cut the Go and C# samples only before top-level lines: no shorter than
    /// their longest run of lines without one (34 in Go, 56 in C#), shorter than the sample.
    /// The demo's `mod tests` has none in its last 615 lines, so it parses whole.
    const SAMPLE_CHUNK: usize = 64;
    /// The same for the Python, Swift, JavaScript, TypeScript and TSX samples, whose longest
    /// run is 28 lines. An HTML document is one element, and a JSON document one value,
    /// with no top-level line inside it, so each parses whole.
    const SHORT_SAMPLE_CHUNK: usize = 32;
    // A sample's chunk sizes: whole alone, or also in chunks of `SAMPLE_CHUNK` or
    // `SHORT_SAMPLE_CHUNK` lines.
    const WHOLE: &[usize] = &[syntax::CHUNK_LINES];
    const CHUNKED: &[usize] = &[syntax::CHUNK_LINES, SAMPLE_CHUNK];
    const SHORT_CHUNKED: &[usize] = &[syntax::CHUNK_LINES, SHORT_SAMPLE_CHUNK];

    #[test]
    fn registry_names_are_gpui_components() {
        assert_eq!(registry_name(Language::Rust), "rust");
        assert_eq!(registry_name(Language::Go), "go");
        assert_eq!(registry_name(Language::CSharp), "csharp");
        assert_eq!(registry_name(Language::Python), "python");
        assert_eq!(registry_name(Language::Swift), "swift");
        assert_eq!(registry_name(Language::Html), "html");
        assert_eq!(registry_name(Language::JavaScript), "javascript");
        assert_eq!(registry_name(Language::TypeScript), "typescript");
        assert_eq!(registry_name(Language::Tsx), "tsx");
        assert_eq!(registry_name(Language::Json), "json");
        assert_eq!(registry_name(Language::Yaml), "yaml");
        assert_eq!(registry_name(Language::Toml), "toml");
        assert_eq!(registry_name(Language::Css), "css");
        assert_eq!(registry_name(Language::C), "c");
        assert_eq!(registry_name(Language::Cpp), "cpp");
        assert_eq!(registry_name(Language::Java), "java");
        assert_eq!(registry_name(Language::Kotlin), "kotlin");
        assert_eq!(registry_name(Language::Markdown), "markdown");
        assert_eq!(registry_name(Language::Bash), "bash");
        assert_eq!(registry_name(Language::Zig), "zig");
    }

    #[test]
    fn the_registry_holds_the_grammars_merge_view_gives() {
        register_queries();
        let registry = LanguageRegistry::singleton();
        for language in LANGUAGES {
            let config = registry.language(registry_name(language));
            let held = config.and_then(|config| config.language);
            assert_eq!(held, Some(language.grammar()), "{language:?}");
        }
    }

    #[test]
    fn every_language_loads_its_grammar() {
        register_queries();
        for language in LANGUAGES {
            let loaded = grammar(language);
            assert!(loaded.is_ok(), "{language:?}: {:?}", loaded.err());
        }
    }

    /// The first line, if any, where `language`'s spans of `source`, parsed in chunks of
    /// `chunk_lines`, draw other styles than the editor's highlighter does.
    fn first_difference(language: Language, source: &str, chunk_lines: usize) -> Option<String> {
        let theme = HighlightTheme::default_light();
        let text = text(source);
        let syntax = chunked(language, Source::Base(0), &text, chunk_lines);
        let mut editor = SyntaxHighlighter::new(registry_name(language));
        editor.update(None, &Rope::from_str(source), None);
        let mut start = 0;
        for (n, line) in text.lines().enumerate() {
            let length = line.trim_end_matches(['\n', '\r']).len();
            let theirs: Vec<_> = editor
                .styles(&(start..start + length), &*theme)
                .into_iter()
                .map(|(range, style)| (range.start - start..range.end - start, style))
                .collect();
            let ours = syntax.line(Source::Base(0), n, &ANY_BYTES, &theme);
            if per_byte(length, &ours) != per_byte(length, &theirs) {
                return Some(format!("line {n}: {line:?}: ours {ours:?}, the editor's {theirs:?}"));
            }
            start += line.len();
        }
        None
    }

    /// Each language's sample and the chunk sizes it parses in.
    fn samples() -> [(Language, &'static str, &'static [usize]); 20] {
        [
            (Language::Rust, include_str!("../../../fixtures/demo/base.txt"), WHOLE),
            (Language::Go, include_str!("../../../fixtures/syntax/sample.go"), CHUNKED),
            (Language::CSharp, include_str!("../../../fixtures/syntax/sample.cs"), CHUNKED),
            (Language::Python, include_str!("../../../fixtures/syntax/sample.py"), SHORT_CHUNKED),
            (Language::Swift, include_str!("../../../fixtures/syntax/sample.swift"), SHORT_CHUNKED),
            (Language::Html, include_str!("../../../fixtures/syntax/sample.html"), WHOLE),
            (
                Language::JavaScript,
                include_str!("../../../fixtures/syntax/sample.js"),
                SHORT_CHUNKED,
            ),
            (
                Language::TypeScript,
                include_str!("../../../fixtures/syntax/sample.ts"),
                SHORT_CHUNKED,
            ),
            (Language::Tsx, include_str!("../../../fixtures/syntax/sample.tsx"), SHORT_CHUNKED),
            (Language::Json, include_str!("../../../fixtures/syntax/sample.json"), WHOLE),
            (Language::Yaml, include_str!("../../../fixtures/syntax/sample.yaml"), SHORT_CHUNKED),
            (Language::Toml, include_str!("../../../fixtures/syntax/sample.toml"), SHORT_CHUNKED),
            (Language::Css, include_str!("../../../fixtures/syntax/sample.css"), SHORT_CHUNKED),
            (Language::C, include_str!("../../../fixtures/syntax/sample.c"), SHORT_CHUNKED),
            (Language::Cpp, include_str!("../../../fixtures/syntax/sample.cpp"), SHORT_CHUNKED),
            (Language::Java, include_str!("../../../fixtures/syntax/sample.java"), SHORT_CHUNKED),
            (Language::Kotlin, include_str!("../../../fixtures/syntax/sample.kt"), SHORT_CHUNKED),
            // The editors parse inline Markdown as one text from the first range with
            // markup to the last, so a block line between two takes inline colours from
            // text a chunk may not hold (`DESIGN.md` §F6.3). Whole, the spans match.
            (Language::Markdown, include_str!("../../../fixtures/syntax/sample.md"), WHOLE),
            (Language::Bash, include_str!("../../../fixtures/syntax/sample.sh"), SHORT_CHUNKED),
            (Language::Zig, include_str!("../../../fixtures/syntax/sample.zig"), SHORT_CHUNKED),
        ]
    }

    #[test]
    fn the_spans_draw_what_the_editors_highlighter_draws() {
        register_queries();
        let theme = HighlightTheme::default_light();
        let samples = samples();
        for (language, source, chunks) in samples {
            // Each sample opens with a line comment, so a grammar that styles nothing fails.
            let first = source.lines().next().unwrap_or_default();
            let text = text(source);
            let syntax = chunked(language, Source::Base(0), &text, syntax::CHUNK_LINES);
            assert_eq!(
                syntax.line(Source::Base(0), 0, &ANY_BYTES, &theme),
                [(0..first.len(), style(&theme, "comment"))],
                "{language:?}"
            );
            for &chunk_lines in chunks {
                assert_eq!(
                    first_difference(language, source, chunk_lines),
                    None,
                    "{language:?}, chunks of {chunk_lines}"
                );
            }
        }
    }

    #[test]
    fn an_html_style_element_takes_the_css_colours() {
        let theme = HighlightTheme::default_light();
        let html = text("<style>\n  a { color: red; }\n</style>\n");
        let syntax = chunked(Language::Html, Source::Base(0), &html, syntax::CHUNK_LINES);
        let line = syntax.line(Source::Base(0), 1, &ANY_BYTES, &theme);
        let color = 6..11;
        assert!(
            line.contains(&(color, style(&theme, "property"))),
            "`color` is a CSS property: {line:?}"
        );
    }

    #[test]
    fn a_markdown_fence_named_bash_or_sh_takes_the_bash_colours() {
        register_queries();
        let theme = HighlightTheme::default_light();
        for info in ["bash", "sh"] {
            let source = text(&format!("```{info}\necho a\n```\n"));
            let syntax = chunked(Language::Markdown, Source::Base(0), &source, syntax::CHUNK_LINES);
            let line =
                per_byte("echo a".len(), &syntax.line(Source::Base(0), 1, &ANY_BYTES, &theme));
            // `echo` is a command name, which Bash's query captures as a function.
            assert_eq!(line[0..4], [style(&theme, "function"); 4], "{info}: {line:?}");
        }
    }

    #[test]
    fn cpp_takes_the_c_captures_and_its_own() {
        register_queries();
        let theme = HighlightTheme::default_light();
        let source = "// c\nint a() { return ns::f(nullptr); }\nclass B {};\n";
        let syntax = chunked(Language::Cpp, Source::Base(0), &text(source), syntax::CHUNK_LINES);
        let bytes = |line: usize, length: usize| {
            per_byte(length, &syntax.line(Source::Base(0), line, &ANY_BYTES, &theme))
        };
        let call = bytes(1, "int a() { return ns::f(nullptr); }".len());
        // `return` is in C's query only; the qualified call and `nullptr` in C++'s only.
        assert_eq!(call[10..16], [style(&theme, "keyword"); 6], "return: {call:?}");
        assert_eq!(call[21..22], [style(&theme, "function")], "f: {call:?}");
        assert_eq!(call[23..30], [style(&theme, "constant"); 7], "nullptr: {call:?}");
        let class = bytes(2, "class B {};".len());
        assert_eq!(class[0..5], [style(&theme, "keyword"); 5], "class: {class:?}");
    }

    #[test]
    fn kotlin_colours_its_control_flow_and_imports_as_keywords() {
        register_queries();
        let theme = HighlightTheme::default_light();
        let source = "import a.b\nfun c() {\n    for (d in e) if (d) f()\n}\n";
        let syntax = chunked(Language::Kotlin, Source::Base(0), &text(source), syntax::CHUNK_LINES);
        let bytes = |line: usize, length: usize| {
            per_byte(length, &syntax.line(Source::Base(0), line, &ANY_BYTES, &theme))
        };
        let import = bytes(0, "import a.b".len());
        assert_eq!(import[0..6], [style(&theme, "keyword"); 6], "import: {import:?}");
        let body = bytes(2, "    for (d in e) if (d) f()".len());
        assert_eq!(body[4..7], [style(&theme, "keyword"); 3], "for: {body:?}");
        assert_eq!(body[17..19], [style(&theme, "keyword"); 2], "if: {body:?}");
    }

    #[test]
    fn a_toggle_turns_the_language_off_and_on() {
        let mut colouring = Colouring::new(Some(Language::Go), Syntax::Highlighted);
        assert_eq!(colouring.language(), Some(Language::Go));
        colouring.toggle();
        assert_eq!(colouring.language(), None);
        assert_eq!(colouring.editor_language(), "plain");
        colouring.toggle();
        assert_eq!(colouring.language(), Some(Language::Go));
        assert_eq!(colouring.editor_language(), "go");
    }

    #[test]
    fn the_editors_colour_their_language_a_chunk_at_a_time() {
        let colouring = Colouring::new(Some(Language::Rust), Syntax::Highlighted);
        assert_eq!(colouring.editor_language(), "rust");
        let factory = colouring.editor_factory().expect("Rust is built in");
        let highlighter = factory("rust").expect("a Rust editor takes it");
        assert_eq!(highlighter.language().as_ref(), "rust");
        assert!(factory("plain").is_none(), "an editor turned plain takes none");
        // Off, the factory still serves the language for when the colours turn on.
        let off = Colouring::new(Some(Language::Rust), Syntax::Plain);
        assert!(off.editor_factory().is_some());
        let none = Colouring::new(None, Syntax::Highlighted);
        assert!(none.editor_factory().is_none());
    }

    #[test]
    fn without_a_language_a_toggle_colours_nothing() {
        let mut colouring = Colouring::new(None, Syntax::Plain);
        colouring.toggle();
        assert_eq!(colouring.language(), None);
        assert_eq!(colouring.editor_language(), "plain");
    }

    #[test]
    fn syntax_off_detects_nothing() {
        let rust = Language::detect([Path::new("a.rs")]);
        assert_eq!(Colouring::new(rust, Syntax::Plain).language(), None);
        assert_eq!(Colouring::new(rust, Syntax::Highlighted).language(), Some(Language::Rust));
    }

    #[test]
    fn an_editor_without_a_language_is_plain() {
        assert_eq!(editor_language(None), "plain");
        assert_eq!(editor_language(Some(Language::Go)), "go");
    }
}
