//! The sentence breakdown's cost, `Analyzer::analyze`, and its stages:
//! the candidates alone (`lattice`), both readings from them
//! (`segment_and_hand`), and the grammar on those readings (`grammar`).
//! On short Tanaka sentences (`examples.utf`) and on news paragraphs near
//! the server's 256-char limit (`data/grammar-news*.txt`), each warm
//! (looped, timed per set) and cold (`_cold`: caches emptied before each
//! sentence, as on a server between requests; timed per sentence). Needs a
//! `jmdict-types/full` build of the dictionary at `JMDICT_BIN`; skips
//! without one.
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

#[path = "../tests/common/mod.rs"]
mod common;

use criterion::{BatchSize, Bencher, Criterion, Throughput, criterion_group, criterion_main};
use grammar_core::GrammarDict;
use jmdict_core::segment;
use sentence_core::Analyzer;
use std::hint::black_box;
use std::sync::OnceLock;

/// Short sentences benched: every `STEP`th of the corpus, `COUNT` of them.
const COUNT: usize = 200;
const STEP: usize = 701;

/// The shortest paragraph benched, in chars.
const PARAGRAPH_CHARS: usize = 200;

/// Read between sentences in the cold sets: twice the benching machine's
/// L3 (16 MiB on a Ryzen 7 2700X), so the dictionary starts out of cache
/// as on a server between sparse requests.
const EVICT_BYTES: usize = 32 << 20;

/// Pushes the caches' contents out by reading a buffer larger than them.
fn evict() {
    static BUF: OnceLock<Vec<u8>> = OnceLock::new();
    let buf = BUF.get_or_init(|| (0..EVICT_BYTES).map(|i| i as u8).collect());
    let sum = buf.iter().step_by(64).fold(0u8, |a, &b| a.wrapping_add(b));
    black_box(sum);
}

/// `f` on one sentence per iteration, the sentences in turn, each from
/// cold caches: the eviction is the untimed setup. One per batch, or the
/// setups would all run first and only the first sentence start cold.
fn cold<T>(b: &mut Bencher<'_>, sentences: &[String], mut f: impl FnMut(usize, &str) -> T) {
    let mut next = 0;
    b.iter_batched(
        || {
            let i = next % sentences.len();
            next += 1;
            evict();
            i
        },
        |i| f(i, &sentences[i]),
        BatchSize::PerIteration,
    );
}

fn dict() -> Option<&'static GrammarDict> {
    static DICT: OnceLock<Option<GrammarDict>> = OnceLock::new();
    DICT.get_or_init(common::load_dicts).as_ref()
}

fn bench_set(c: &mut Criterion, analyzer: &Analyzer<'_>, name: &str, sentences: &[String]) {
    let mut g = c.benchmark_group(name);
    g.throughput(Throughput::Elements(sentences.len() as u64));
    g.sample_size(10);
    g.bench_function("analyze", |b| {
        b.iter(|| {
            for s in sentences {
                black_box(analyzer.analyze(black_box(s)));
            }
        })
    });
    g.bench_function("lattice", |b| {
        b.iter(|| {
            for s in sentences {
                black_box(segment::lattice_size(black_box(s)));
            }
        })
    });
    g.bench_function("segment_and_hand", |b| {
        b.iter(|| {
            for s in sentences {
                black_box(segment::segment_and_hand(black_box(s)));
            }
        })
    });
    // The readings are cloned in: a small part of the time.
    let readings: Vec<_> = sentences
        .iter()
        .map(|s| segment::segment_and_hand(s))
        .collect();
    g.bench_function("grammar", |b| {
        b.iter(|| {
            for (s, (learned, hand)) in sentences.iter().zip(&readings) {
                black_box(analyzer.analyze_segmented(black_box(s), learned.clone(), hand));
            }
        })
    });
    g.finish();
    // The same from cold caches: the server's case.
    // Timed per sentence, not per set.
    let mut g = c.benchmark_group(format!("{name}_cold"));
    g.throughput(Throughput::Elements(1));
    g.sample_size(10);
    g.bench_function("analyze", |b| {
        cold(b, sentences, |_, s| analyzer.analyze(s))
    });
    g.bench_function("lattice", |b| {
        cold(b, sentences, |_, s| segment::lattice_size(s))
    });
    g.bench_function("segment_and_hand", |b| {
        cold(b, sentences, |_, s| segment::segment_and_hand(s))
    });
    g.bench_function("grammar", |b| {
        cold(b, sentences, |i, s| {
            let (learned, hand) = &readings[i];
            analyzer.analyze_segmented(s, learned.clone(), hand)
        })
    });
    g.finish();
}

fn bench_analyze(c: &mut Criterion) {
    let Some(dict) = dict() else {
        eprintln!("skipping analyze_bench: set JMDICT_BIN to a full jmdict.bin");
        return;
    };
    let short = common::tanaka(STEP, COUNT);
    if short.is_empty() {
        eprintln!("skipping analyze_bench: no examples.utf at the repo root");
        return;
    }
    let analyzer = Analyzer::new(dict);
    bench_set(c, &analyzer, "short", &short);
    // The learned and hand segmenters alone, as tuned.
    let mut g = c.benchmark_group("short");
    g.throughput(Throughput::Elements(short.len() as u64));
    g.sample_size(10);
    g.bench_function("segment_learned", |b| {
        b.iter(|| {
            for s in &short {
                black_box(segment::segment(black_box(s)));
            }
        })
    });
    g.bench_function("segment_hand", |b| {
        let costs = segment::Costs::default();
        b.iter(|| {
            for s in &short {
                black_box(segment::segment_with(black_box(s), &costs));
            }
        })
    });
    g.finish();
    let long = common::paragraphs(PARAGRAPH_CHARS);
    if long.is_empty() {
        eprintln!("skipping the long set: no data/grammar-news*.txt");
        return;
    }
    bench_set(c, &analyzer, "long", &long);
}

criterion_group!(benches, bench_analyze);
criterion_main!(benches);
