//! Which particles each JLPT verb, or noun with する, takes in the Tanaka
//! corpus: a report to choose the patterns of `data/word-particles.tsv`
//! from (試験に合格する), read by a person, never copied as it is.
//!
//! ```sh
//! JMDICT_BIN=path/to/jmdict.bin cargo test --release -p jmdict-core \
//!     --test word_particles -- --ignored --nocapture
//! ```
//!
//! `JMDICT_BIN` is a `jmdict-types/full` build. The report goes to
//! `target/word-particles.tsv`, most used words first: the word, its level,
//! its uses, then for each particle its count, the nouns most often before
//! it and its shortest sentences.
//!
//! Left out: は and も alone (they hide the particle), に after a time, で (a
//! place or a means, any verb takes it), and passive, causative and
//! potential uses, whose particles are the form's rather than the word's.

// Test-only code: the workspace's production lints don't apply.
#![allow(clippy::panic, clippy::print_stderr)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use deinflect::Reason;
use jmdict_core::segment::{Word, segment, split_phrase};
use jmdict_types::Class;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
/// Nouns and sentences shown per particle.
const NOUNS: usize = 6;
const SENTENCES: usize = 3;
/// Words between a word and its particle, at most.
const REACH: usize = 12;

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("can't read {path}: {e}"))
}

fn text(chars: &[char], w: &Word) -> String {
    chars
        .get(w.start..w.end())
        .unwrap_or_default()
        .iter()
        .collect()
}

/// The sentence's words, the phrases JMdict lists whole (気に入る) cut into
/// theirs.
fn words(sentence: &str, chars: &[char]) -> Vec<Word> {
    let mut out = Vec::new();
    for w in segment(sentence) {
        let after: String = chars.get(w.end()..).unwrap_or_default().iter().collect();
        match w
            .phrase
            .then(|| split_phrase(&text(chars, &w), &after, w.reasons))
            .flatten()
        {
            Some(parts) => out.extend(parts.into_iter().map(|mut p| {
                p.start += w.start;
                p
            })),
            None => out.push(w),
        }
    }
    out
}

fn has(w: &Word, reasons: &[Reason]) -> bool {
    w.reasons.iter().any(|r| reasons.contains(&r))
}

/// A verb, or a noun with する.
fn is_predicate(w: &Word) -> bool {
    w.class == Class::Verb || has(w, &[Reason::SuruStem])
}

/// The particle under a topic or も: に for には.
fn case_particle(s: &str) -> Option<&'static str> {
    Some(match s {
        "に" | "には" | "にも" => "に",
        "を" => "を",
        "と" | "とは" | "とも" => "と",
        "へ" | "へは" | "へも" => "へ",
        "が" => "が",
        "から" | "からは" | "からも" => "から",
        _ => return None,
    })
}

/// A noun に marks as when, not as what the verb is about.
fn is_time(noun: &str) -> bool {
    const ENDS: [&str; 28] = [
        "時", "半", "曜", "分", "日", "月", "年", "週", "朝", "夜", "晩", "昼", "夕方", "前", "後",
        "間", "際", "頃", "ころ", "とき", "うち", "度", "春", "夏", "秋", "冬", "末", "ため",
    ];
    ENDS.iter().any(|e| noun.ends_with(e))
}

/// The noun and particle pairs of the predicate at `at`, nearest first: back
/// to the verb, adjective or punctuation before it.
fn pairs(chars: &[char], words: &[Word], at: usize) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = Vec::new();
    let mut next_start = words.get(at).map_or(0, |w| w.start);
    // The word last seen, to the right of the one read.
    let mut right = Class::Verb;
    for i in (at.saturating_sub(REACH)..at).rev() {
        let Some(w) = words.get(i) else { break };
        // Punctuation, or a clause ending in a predicate.
        if w.end() != next_start || is_predicate(w) || w.class == Class::Adjective {
            break;
        }
        next_start = w.start;
        let seen_right = std::mem::replace(&mut right, w.class);
        if w.class != Class::Particle && w.class != Class::Expression {
            continue;
        }
        let Some(p) = case_particle(&text(chars, w)) else {
            continue;
        };
        let Some(noun) = i.checked_sub(1).and_then(|j| words.get(j)) else {
            break;
        };
        let nominal = matches!(noun.class, Class::Noun | Class::Suffix | Class::Unknown);
        if noun.end() != w.start || !nominal || has(noun, &[Reason::SuruStem]) {
            continue;
        }
        let name = text(chars, noun);
        // 6時に出発する; 母と父に会う, where と joins two nouns.
        let joins = p == "と" && !out.is_empty() && matches!(seen_right, Class::Noun);
        if (p == "に" && is_time(&name)) || joins || out.iter().any(|(_, q)| *q == p) {
            continue;
        }
        out.push((name, p));
    }
    out
}

#[derive(Default)]
struct Uses {
    count: usize,
    nouns: HashMap<String, usize>,
    sentences: Vec<String>,
}

#[derive(Default)]
struct Tally {
    total: usize,
    bare: usize,
    particles: BTreeMap<&'static str, Uses>,
}

#[test]
#[ignore = "a report; needs JMDICT_BIN (a `full` build) and examples.utf"]
fn particles_of_the_jlpt_words() {
    let path = std::env::var("JMDICT_BIN").expect("set JMDICT_BIN to a full jmdict.bin");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("can't read {path}: {e}"));
    jmdict_core::init(&bytes).expect("init: is JMDICT_BIN a `full` build?");

    let jlpt = read(&format!("{ROOT}/data/jlpt-words.tsv"));
    let levels: Vec<(u32, &str)> = jlpt
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .filter_map(|(seq, level)| Some((seq.parse().ok()?, level)))
        .collect();
    let wanted: HashSet<u32> = levels.iter().map(|l| l.0).collect();

    let corpus = read(&format!("{ROOT}/examples.utf"));
    let sentences: HashSet<&str> = corpus
        .lines()
        .filter_map(|l| l.strip_prefix("A: "))
        .filter_map(|l| l.split('\t').next())
        .collect();
    // Shortest first, so the first ones kept are the ones to show.
    let mut sentences: Vec<&str> = sentences.into_iter().collect();
    sentences.sort_by_key(|s| (s.chars().count(), *s));

    let mut tallies: HashMap<u32, Tally> = HashMap::new();
    for s in &sentences {
        let chars: Vec<char> = s.chars().collect();
        let ws = words(s, &chars);
        for (i, w) in ws.iter().enumerate() {
            let Some(seq) = w.entry.map(|e| e.sequence.to_native()) else {
                continue;
            };
            let other_frame = [Reason::Passive, Reason::Causative, Reason::Potential];
            if !wanted.contains(&seq) || !is_predicate(w) || has(w, &other_frame) {
                continue;
            }
            let tally = tallies.entry(seq).or_default();
            tally.total += 1;
            let found = pairs(&chars, &ws, i);
            if found.is_empty() {
                tally.bare += 1;
            }
            for (noun, p) in found {
                let uses = tally.particles.entry(p).or_default();
                uses.count += 1;
                *uses.nouns.entry(noun).or_default() += 1;
                if uses.sentences.len() < SENTENCES {
                    uses.sentences.push((*s).to_owned());
                }
            }
        }
    }

    let mut out = String::from("word\tseq\tlevel\tuses\tbare\tparticle\tcount\tnouns\tsentences\n");
    for (seq, level) in &levels {
        let (Some(t), Ok(Some(label))) = (tallies.get(seq), jmdict_core::word_label(*seq)) else {
            continue;
        };
        let mut by_count: Vec<_> = t.particles.iter().collect();
        by_count.sort_by_key(|(_, u)| std::cmp::Reverse(u.count));
        for (p, u) in by_count {
            let mut nouns: Vec<_> = u.nouns.iter().collect();
            nouns.sort_by_key(|(n, c)| (std::cmp::Reverse(**c), n.as_str()));
            let nouns: Vec<String> = nouns
                .iter()
                .take(NOUNS)
                .map(|(n, c)| format!("{n} {c}"))
                .collect();
            let _ = writeln!(
                out,
                "{}\t{seq}\t{level}\t{}\t{}\t{p}\t{}\t{}\t{}",
                label.headword,
                t.total,
                t.bare,
                u.count,
                nouns.join(", "),
                u.sentences.join(" | "),
            );
        }
    }
    let report = format!("{ROOT}/target/word-particles.tsv");
    std::fs::write(&report, out).unwrap_or_else(|e| panic!("can't write {report}: {e}"));
    eprintln!("{} words; see {report}", tallies.len());
}
