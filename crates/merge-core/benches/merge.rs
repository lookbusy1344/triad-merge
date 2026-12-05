//! Spec §9 targets on triples from the seeded generator, in git and jj mode, and on word
//! conflicts at jj's word level (`docs/DESIGN.md` §B6). `script/check-bench` compares the results against the
//! targets.
#![expect(
    clippy::expect_used,
    reason = "benchmark: a failed setup stops the run, named by its message"
)]

use merge_core::index::RegionIx;
use std::hint::black_box;
use std::time::{Duration, Instant};

use criterion::{BatchSize, BenchmarkId, Criterion, criterion_group, criterion_main};
use merge_core::diff::DiffOptions;
use merge_core::diff2::{DiffDocument, Side, moves, regions};
use merge_core::document::{Command, EditBatch, Labels, MergeDocument, MergeOptions, TextPatch};
use merge_core::merge3::{HunkLevel, Inputs, LEFT, RIGHT, Semantics, Source, align};
use merge_core::testing::{Triple, generate, generate_braced_changes, generate_word_conflicts};
use merge_core::text::Text;

const SEED: u64 = 0x5EED;
const SIZES: [usize; 3] = [10_000, 100_000, 1_000_000];
/// Keystrokes typed into one fresh document before the next is taken.
const KEYSTROKES: u64 = 1_000;
const SAMPLES: usize = 10;
/// Word-level benches: one conflict every this many lines (many small conflicts), or on
/// every line (one conflict as large as the file).
const WORD_SPACINGS: [(&str, usize); 2] = [("small", 20), ("large", 1)];

fn decode(triple: &Triple) -> Inputs {
    let text = |s: &str| Text::decode(s.as_bytes()).expect("generated text decodes");
    Inputs::three_way(text(&triple.base), text(&triple.left), text(&triple.right))
}

fn load(triple: &Triple, options: MergeOptions) -> MergeDocument {
    MergeDocument::new(decode(triple), options, Labels::three_way("left", "base", "right"))
        .expect("three labels fit")
}

fn jj() -> MergeOptions {
    MergeOptions { semantics: Semantics::Jj, ..MergeOptions::default() }
}

fn jj_by_word() -> MergeOptions {
    MergeOptions { hunk_level: HunkLevel::Word, ..jj() }
}

fn benches(c: &mut Criterion) {
    let mut group = c.benchmark_group("merge");
    group.sample_size(SAMPLES);
    for lines in SIZES {
        let triple = generate(lines, SEED);
        let doc = load(&triple, MergeOptions::default());
        let middle = doc.regions().len() / 2;

        group.bench_with_input(BenchmarkId::new("load", lines), &triple, |b, t| {
            b.iter(|| load(black_box(t), MergeOptions::default()));
        });
        group.bench_with_input(BenchmarkId::new("load-jj", lines), &triple, |b, t| {
            b.iter(|| load(black_box(t), jj()));
        });
        // git's histogram on the braced pair: `}` on every other unit, and each region's
        // anchor at its front (`DESIGN.md` §B6).
        let (braced_base, braced_left) = generate_braced_changes(lines);
        // Right keeps base: the bench needs only the one diff, and right's is empty.
        let braced = Triple { right: braced_base.clone(), base: braced_base, left: braced_left };
        group.bench_with_input(BenchmarkId::new("load-braced", lines), &braced, |b, t| {
            b.iter(|| load(black_box(t), MergeOptions::default()));
        });
        for (size, spacing) in WORD_SPACINGS {
            let triple = generate_word_conflicts(lines, spacing);
            let id = BenchmarkId::new(format!("load-word-{size}"), lines);
            group.bench_with_input(id, &triple, |b, t| {
                b.iter(|| load(black_box(t), jj_by_word()));
            });
        }
        group.bench_with_input(BenchmarkId::new("decode", lines), &triple, |b, t| {
            b.iter(|| decode(black_box(t)));
        });
        let inputs = decode(&triple);
        for (name, options) in [("align", MergeOptions::default()), ("align-jj", jj())] {
            group.bench_with_input(BenchmarkId::new(name, lines), &inputs, |b, i| {
                b.iter(|| align(black_box(i), &options.alignment()));
            });
        }
        group.bench_with_input(BenchmarkId::new("output", lines), &doc, |b, d| {
            b.iter(|| d.output());
        });
        group.bench_with_input(BenchmarkId::new("toggle", lines), &doc, |b, d| {
            let mut doc = d.clone();
            let sides = [Source::Side(LEFT), Source::Side(RIGHT)];
            let mut turn = 0;
            b.iter(|| {
                turn ^= 1;
                doc.apply(Command::Toggle { region: RegionIx::new(middle), source: sides[turn] })
            });
        });
        // Each sample types runs of KEYSTROKES characters at the caret into a fresh copy.
        group.bench_with_input(BenchmarkId::new("keystroke", lines), &doc, |b, d| {
            let start = d.region_bytes(RegionIx::new(middle)).start;
            b.iter_custom(|iters| {
                let mut total = Duration::ZERO;
                let mut left = iters;
                while left > 0 {
                    let run = left.min(KEYSTROKES);
                    let mut doc = d.clone();
                    let timer = Instant::now();
                    for at in start..start + usize::try_from(run).expect("run fits usize") {
                        let key = TextPatch { range: at..at, text: "x".to_owned() };
                        black_box(doc.apply(Command::Edit(EditBatch(vec![key]))))
                            .expect("keystroke fits");
                    }
                    total += timer.elapsed();
                    left -= run;
                }
                total
            });
        });
    }
    group.finish();
}

/// The two-way diff's load, regions and moves, on a generated pair and on blocks that all
/// start with `}` (spec §4.6, §9). `}` repeats on every other unit of the braced pair, which
/// git's histogram anchors on one run at a time (`DESIGN.md` §B6).
fn diff_benches(c: &mut Criterion) {
    let text = |s: &str| Text::decode(s.as_bytes()).expect("generated text decodes");
    let mut group = c.benchmark_group("merge");
    group.sample_size(SAMPLES);
    for lines in SIZES {
        let triple = generate(lines, SEED);
        let (braced_left, braced_right) = generate_braced_changes(lines);
        let pairs = [
            ("diff-load", text(&triple.base), text(&triple.right), DiffOptions::default()),
            ("diff-load-braced", text(&braced_left), text(&braced_right), DiffOptions::default()),
        ];
        for (name, left, right, opts) in &pairs {
            group.bench_with_input(BenchmarkId::new(*name, lines), &(left, right), |b, (l, r)| {
                b.iter(|| DiffDocument::new(black_box(l), black_box(r), opts.clone()));
            });
            let found = regions(left, right, opts);
            let id = BenchmarkId::new(format!("{name}-moves"), lines);
            group.bench_with_input(id, &found, |b, found| {
                b.iter(|| moves(black_box(left), black_box(right), found, opts));
            });
        }
    }
    group.finish();
}

/// A recompute after one keystroke on the left, as a diff window runs it (`DESIGN.md` §A4.7).
/// `diff-recompute`: the window was idle, so no job holds either side's flattened text and
/// both flatten again. `diff-recompute-held`: an earlier job still holds both, so only the
/// edited left flattens, as it would if the buffer kept its text.
fn recompute_benches(c: &mut Criterion) {
    let text = |s: &str| Text::decode(s.as_bytes()).expect("generated text decodes");
    let keystroke = || EditBatch(vec![TextPatch { range: 0..0, text: "x".to_owned() }]);
    let mut group = c.benchmark_group("merge");
    group.sample_size(SAMPLES);
    for lines in SIZES {
        let triple = generate(lines, SEED);
        let (left, right) = (text(&triple.base), text(&triple.right));
        // Each run takes a fresh document: a clone would share the opened texts, which the
        // first job takes.
        let opened = || {
            let doc = DiffDocument::new(&left, &right, DiffOptions::default());
            let first = doc.recompute();
            (doc, first)
        };
        group.bench_function(BenchmarkId::new("diff-recompute", lines), |b| {
            b.iter_batched(
                || {
                    let (mut doc, first) = opened();
                    drop(first.run());
                    doc.edit(Side::Left, keystroke()).expect("keystroke fits");
                    doc
                },
                |doc| doc.recompute().run(),
                BatchSize::PerIteration,
            );
        });
        group.bench_function(BenchmarkId::new("diff-recompute-held", lines), |b| {
            b.iter_batched(
                || {
                    let (mut doc, first) = opened();
                    // One clone runs and fills the texts the other holds.
                    drop(first.clone().run());
                    doc.edit(Side::Left, keystroke()).expect("keystroke fits");
                    (doc, first)
                },
                |(doc, held)| (doc.recompute().run(), held),
                BatchSize::PerIteration,
            );
        });
    }
    group.finish();
}

criterion_group!(merge, benches, diff_benches, recompute_benches);
criterion_main!(merge);
