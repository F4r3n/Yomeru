//! The sentence breakdown's cost: `Analyzer::analyze` (the words and the
//! grammar points), and its two segmenters alone, on a spread of Tanaka
//! corpus sentences (`examples.utf`). Needs a `jmdict-types/full` build of
//! the dictionary at `JMDICT_BIN`; skips without one.
//!
//! Run: `JMDICT_BIN=path/to/jmdict.bin cargo bench -p sentence-core`

// Bench harness: unwrap/expect/indexing on known-good fixtures and stderr
// notes are fine here.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::print_stderr
)]

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use grammar_core::{GrammarDict, compile};
use jmdict_core::segment;
use sentence_core::Analyzer;
use std::hint::black_box;
use std::sync::OnceLock;

/// Sentences benched: every `STEP`th of the corpus, `COUNT` of them.
const COUNT: usize = 200;
const STEP: usize = 701;

fn sentences() -> Vec<String> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples.utf");
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter_map(|l| l.strip_prefix("A: "))
        .filter_map(|l| l.split('\t').next())
        .step_by(STEP)
        .take(COUNT)
        .map(str::to_owned)
        .collect()
}

/// The grammar dictionary, once JMdict is loaded; `None` without it.
fn dict() -> Option<&'static GrammarDict> {
    static DICT: OnceLock<Option<GrammarDict>> = OnceLock::new();
    DICT.get_or_init(|| {
        let path = std::env::var("JMDICT_BIN").ok()?;
        let bytes = std::fs::read(&path)
            .map_err(|e| eprintln!("skipping: can't read {path}: {e}"))
            .ok()?;
        jmdict_core::init(&bytes).expect("init: is JMDICT_BIN a `full` build?");
        let toml = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/grammar.toml");
        let compiled = compile(&std::fs::read_to_string(toml).unwrap()).unwrap();
        Some(GrammarDict::from_bytes(&compiled.bytes).unwrap())
    })
    .as_ref()
}

fn bench_analyze(c: &mut Criterion) {
    let Some(dict) = dict() else {
        eprintln!("skipping analyze_bench: set JMDICT_BIN to a full jmdict.bin");
        return;
    };
    let sentences = sentences();
    if sentences.is_empty() {
        eprintln!("skipping analyze_bench: no examples.utf at the repo root");
        return;
    }
    let analyzer = Analyzer::new(dict);
    let mut g = c.benchmark_group("sentence");
    g.throughput(Throughput::Elements(sentences.len() as u64));
    g.sample_size(10);
    g.bench_function("analyze", |b| {
        b.iter(|| {
            for s in &sentences {
                black_box(analyzer.analyze(black_box(s)));
            }
        })
    });
    g.bench_function("segment_learned", |b| {
        b.iter(|| {
            for s in &sentences {
                black_box(segment::segment(black_box(s)));
            }
        })
    });
    g.bench_function("segment_hand", |b| {
        let costs = segment::Costs::default();
        b.iter(|| {
            for s in &sentences {
                black_box(segment::segment_with(black_box(s), &costs));
            }
        })
    });
    g.finish();
}

criterion_group!(benches, bench_analyze);
criterion_main!(benches);
