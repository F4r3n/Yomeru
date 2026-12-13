// Offline build CLI: progress/diagnostic output to stderr is intentional.
#![allow(clippy::print_stderr)]

mod groups;
mod kanjivg;
mod parser;
mod serializer;
mod strokes;

use anyhow::{Context, Result};
use clap::Parser;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "kanjidic-build",
    about = "Build binary KANJIDIC2 index from XML"
)]
struct Args {
    #[arg(short, long)]
    input: PathBuf,
    #[arg(short, long, default_value = "extension/data/kanjidic.bin")]
    output: PathBuf,
    /// KanjiVG XML (the single-file release) to take each kanji's parts from.
    #[arg(long)]
    kanjivg: Option<PathBuf>,
    /// Also write the merged entries as JSON, for offline tools such as
    /// the kanji-mnemonics skill's `next_kanji.py`.
    #[arg(long)]
    dump_json: Option<PathBuf>,
    /// Also write each kanji's grade and frequency rank
    /// (`data/kanji-groups.tsv`).
    #[arg(long, requires_all = ["frequency", "examples"])]
    groups_out: Option<PathBuf>,
    /// Wikipedia kanji frequency CSV, for ranks past the everyday kanji
    /// (`data/kanji-frequency-wikipedia.csv`).
    #[arg(long)]
    frequency: Option<PathBuf>,
    /// `examples.utf` (Tatoeba sentences), for the everyday kanji's ranks.
    #[arg(long)]
    examples: Option<PathBuf>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    eprintln!("Parsing KANJIDIC2 XML from {:?}...", args.input);
    let mut entries = parser::parse_kanjidic(&args.input)?;
    eprintln!("Parsed {} entries.", entries.len());
    let mut strokes = HashMap::new();
    if let Some(path) = &args.kanjivg {
        eprintln!("Parsing KanjiVG from {:?}...", path);
        let raw = std::fs::read(path).with_context(|| format!("Failed to open {path:?}"))?;
        let mut parts = kanjivg::parse_kanjivg_bytes(&raw)?;
        strokes = strokes::parse_strokes(&raw)?;
        let differ = entries
            .iter()
            .filter(|e| {
                strokes
                    .get(&e.literal)
                    .is_some_and(|s| s.len() != usize::from(e.stroke_count))
            })
            .count();
        eprintln!(
            "Took strokes for {} kanji ({differ} with a stroke count other than KANJIDIC's).",
            strokes.len()
        );
        let mut with_parts = 0usize;
        for e in &mut entries {
            if let Some(p) = parts.remove(&e.literal) {
                e.parts = p;
                with_parts += 1;
            }
        }
        eprintln!("Added parts to {with_parts} entries.");
    }
    if let Some(path) = &args.dump_json {
        eprintln!("Dumping JSON to {:?}...", path);
        let file = std::io::BufWriter::new(std::fs::File::create(path)?);
        serde_json::to_writer(file, &entries)?;
    }
    if let (Some(path), Some(freq), Some(examples)) =
        (&args.groups_out, &args.frequency, &args.examples)
    {
        let wikipedia = groups::parse_frequency_csv(&std::fs::read_to_string(freq)?)?;
        let counts = groups::count_examples(&std::fs::read_to_string(examples)?);
        let by_frequency = groups::everyday_order(&counts, &wikipedia);
        eprintln!("Writing kanji groups to {:?}...", path);
        std::fs::write(path, groups::groups_tsv(&entries, &by_frequency))?;
    }
    eprintln!("Serializing to {:?}...", args.output);
    serializer::write_index(&entries, &strokes, &args.output)?;
    let size = std::fs::metadata(&args.output)?.len();
    eprintln!("Done. Output size: {:.2} MB", size as f64 / 1_048_576.0);
    Ok(())
}
