//! How well `segment::segment` splits real sentences, measured against
//! the word split of the Tanaka corpus (`examples.utf`'s `B:` lines). A
//! report, not a pass/fail test: it prints the scores and the commonest
//! disagreements, so a change to the segmenter can be compared with the
//! last run.
//!
//! ```sh
//! JMDICT_BIN=path/to/jmdict.bin cargo test --release -p jmdict-core \
//!     --test segmentation -- --ignored --nocapture
//! ```
//!
//! `JMDICT_BIN` must be a `jmdict-types/full` build (see `real_dict.rs`).
//! `SEG_REPORT=path.tsv` also writes every disagreement, one per line, and
//! `SEG_COSTS=no_freq=1500,word=900` tries other costs (`segment::Costs`).
//!
//! Scores when the lattice came in (2026-11-19), word / boundary F1, right
//! entry, sentences split exactly: longest match at each point 79.3 / 89.2
//! / 94.8 / 38.9%; lattice 88.5 / 94.8 / 97.7 / 56.5%; with the ichidan check, `vs`
//! nouns kept out of verbs and the lattice-only verb forms (2026-11-19)
//! 88.9 / 95.0 / 97.7 / 57.6%.
//!
//! The corpus' split is a convention as much as a truth: it sometimes keeps
//! a particle with its word (私{私の}) or a whole ending as one token
//! (ですか). A disagreement is a case to look at, not always an error.

#![allow(
    clippy::panic,
    clippy::print_stderr,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::cast_lossless,
    clippy::cast_precision_loss
)]

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;

use jmdict_core::segment::Word;
use jmdict_types::ArchivedWordEntry;

/// One word of a `B:` line, located in its sentence.
struct Gold {
    start: usize,
    len: usize,
    /// The dictionary form the corpus gives (無い for ない).
    headword: String,
    /// An explicit JMdict sequence, `で(#2028980)`.
    sequence: Option<u32>,
}

/// One `B:` token: `headword(reading)[sense]{surface}~`, or
/// `headword(#seq)`. Returns the headword, the surface as written in the
/// sentence and the sequence if any.
fn parse_token(tok: &str) -> (String, String, Option<u32>) {
    let tok = tok.trim_end_matches('~');
    let surface = tok
        .split_once('{')
        .and_then(|(_, r)| r.split_once('}'))
        .map(|(s, _)| s.to_owned());
    let head_end = tok.find(['(', '[', '{']).unwrap_or(tok.len());
    let headword = tok[..head_end].to_owned();
    let sequence = tok
        .split_once("(#")
        .and_then(|(_, r)| r.split_once(')'))
        .and_then(|(n, _)| n.parse().ok());
    let surface = surface.unwrap_or_else(|| headword.clone());
    (headword, surface, sequence)
}

/// Full-width ASCII (３つ in `B:` lines, 3つ in the sentence) as ASCII,
/// char for char, so spans stay the same.
fn narrow(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// The corpus keeps some particles with the word before (私{私の},
/// 有名{有名な}); a breakdown shows them apart, so the gold does too. A
/// noun with する stays one word (勉強{勉強した}), as the segmenter reads it. Returns the word's own length in chars and the
/// headword of what follows, when the token splits.
fn glued(headword: &str, surface: &str) -> Option<(usize, &'static str)> {
    let rest = surface.strip_prefix(headword).filter(|r| !r.is_empty())?;
    let own = headword.chars().count();
    match rest {
        "の" => Some((own, "の")),
        "な" => Some((own, "な")),
        "に" => Some((own, "に")),
        "と" => Some((own, "と")),
        _ => None,
    }
}

/// The `B:` tokens of `sentence` with their char spans, found left to
/// right; `None` when one can't be found (the line doesn't match its
/// sentence).
fn align(sentence: &str, b_line: &str) -> Option<Vec<Gold>> {
    let chars: Vec<char> = narrow(sentence).chars().collect();
    let mut at = 0;
    let mut out = Vec::new();
    for tok in b_line.split_whitespace() {
        let (headword, surface, sequence) = parse_token(&narrow(tok));
        let needle: Vec<char> = surface.chars().collect();
        if needle.is_empty() {
            return None;
        }
        let start = (at..=chars.len().checked_sub(needle.len())?)
            .find(|&i| chars[i..i + needle.len()] == needle[..])?;
        // Tokens skip punctuation and the like, and names the corpus
        // leaves out (トム, 田中): katakana, or up to 3 kanji. Any other
        // Japanese text between two tokens means a mismatch.
        let gap: Vec<char> = chars[at..start]
            .iter()
            .copied()
            .filter(|&c| japanese_utils::is_japanese(c))
            .collect();
        let name = gap
            .iter()
            .all(|&c| ('ァ'..='ヺ').contains(&c) || c == 'ー' || c == '・')
            || (gap.len() <= 3 && gap.iter().all(|&c| japanese_utils::is_kanji(c)));
        if !name {
            return None;
        }
        at = start + needle.len();
        if let Some((own, next)) = glued(&headword, &surface) {
            out.push(Gold {
                start,
                len: own,
                headword,
                sequence,
            });
            out.push(Gold {
                start: start + own,
                len: needle.len() - own,
                headword: next.to_owned(),
                sequence: None,
            });
            continue;
        }
        out.push(Gold {
            start,
            len: needle.len(),
            headword,
            sequence,
        });
    }
    Some(out)
}

/// `(A sentence, B line)` pairs of the corpus.
fn corpus() -> Vec<(String, String)> {
    let path = std::env::var("EXAMPLES_UTF")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples.utf").into());
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("can't read {path} (set EXAMPLES_UTF): {e}"));
    let mut out = Vec::new();
    let mut lines = text.lines();
    while let Some(l) = lines.next() {
        let Some(a) = l.strip_prefix("A: ") else {
            continue;
        };
        let Some(b) = lines.next().and_then(|l| l.strip_prefix("B: ")) else {
            continue;
        };
        out.push((
            a.split('\t').next().unwrap_or_default().to_owned(),
            b.to_owned(),
        ));
    }
    out
}

#[derive(Default)]
struct Counts {
    gold: usize,
    pred: usize,
    both: usize,
}

impl Counts {
    fn f1(&self) -> f64 {
        let p = self.both as f64 / self.pred.max(1) as f64;
        let r = self.both as f64 / self.gold.max(1) as f64;
        2.0 * p * r / (p + r).max(f64::EPSILON)
    }

    fn line(&self, name: &str) -> String {
        let p = self.both as f64 / self.pred.max(1) as f64;
        let r = self.both as f64 / self.gold.max(1) as f64;
        let f = 2.0 * p * r / (p + r).max(f64::EPSILON);
        format!(
            "{name:<10} precision {:5.1}%  recall {:5.1}%  F1 {:5.1}%",
            p * 100.0,
            r * 100.0,
            f * 100.0
        )
    }
}

fn entry_is(e: &ArchivedWordEntry, g: &Gold) -> bool {
    if let Some(seq) = g.sequence {
        return e.sequence.to_native() == seq;
    }
    e.kanji_forms.iter().any(|k| k.text.as_str() == g.headword)
        || e.reading_forms
            .iter()
            .any(|r| r.text.as_str() == g.headword)
}

/// The words of `sentence` as `segment::segment` reads them (the shipped
/// weights on the hand costs), with the costs of `SEG_COSTS`; with
/// `SEG_MODEL` (a report `train_segmenter` wrote, feature `train`), as that
/// model reads them; with `SEG_HAND`, by the hand costs alone
/// (`segment_with`).
fn split(sentence: &str) -> Vec<Word> {
    let costs = jmdict_core::segment::Costs::default()
        .with(&std::env::var("SEG_COSTS").unwrap_or_default())
        .unwrap();
    if std::env::var("SEG_HAND").is_ok() {
        return jmdict_core::segment::segment_with(sentence, &costs);
    }
    #[cfg(feature = "train")]
    if let Some(model) = model() {
        return model.segment_with(sentence, &costs);
    }
    jmdict_core::segment::learned::builtin().segment_with(sentence, &costs)
}

#[cfg(feature = "train")]
fn model() -> Option<&'static jmdict_core::segment::learned::Model> {
    static MODEL: std::sync::OnceLock<Option<jmdict_core::segment::learned::Model>> =
        std::sync::OnceLock::new();
    MODEL
        .get_or_init(|| {
            let path = std::env::var("SEG_MODEL").ok()?;
            let text =
                std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("can't read {path}: {e}"));
            Some(jmdict_core::segment::learned::Model::from_tsv(&text))
        })
        .as_ref()
}

/// Whether corpus sentence `i` is scored: `SEG_SPLIT=test` keeps every
/// 10th (the held-out tenth `train_segmenter` never sees), `train` the
/// rest; unset, all.
fn in_split(i: usize) -> bool {
    match std::env::var("SEG_SPLIT").as_deref() {
        Ok("test") => i.is_multiple_of(10),
        Ok("train") => !i.is_multiple_of(10),
        _ => true,
    }
}

fn kana(chars: &[char]) -> bool {
    !chars.is_empty() && chars.iter().all(|&c| japanese_utils::is_kana(c))
}

fn digit(c: char) -> bool {
    c.is_ascii_digit() || ('０'..='９').contains(&c)
}

/// Whether the boundary at `p`, which only one side has, is a matter of
/// convention rather than a wrong split: function words in kana that one
/// side keeps whole (では, という, ことに / に|なる, よう|な, すべて|の),
/// or a split after the stem of a word we read as conjugated (成功|する,
/// 行き|たい). `gold` and `pred` are `(start, len)` spans, the gold's
/// leading digits left out.
fn convention(
    p: usize,
    chars: &[char],
    gold: &[(usize, usize)],
    pred: &[Word],
    gold_has: bool,
) -> bool {
    use jmdict_core::segment::Class as C;
    let text = |s: usize, l: usize| &chars[s..s + l];
    if gold_has {
        // We read one word over it.
        let Some(t) = pred.iter().find(|w| w.start < p && p < w.start + w.len) else {
            return false;
        };
        let surface = text(t.start, t.len);
        let function = |c: &C| {
            matches!(
                c,
                C::Expression | C::Particle | C::Auxiliary | C::Conjunction
            )
        };
        if kana(surface)
            && (function(&t.class)
                || t.entry.is_some_and(|e| {
                    jmdict_core::segment::classes(e)
                        .iter()
                        .any(|c| function(&c))
                }))
        {
            return true;
        }
        // An adjective's さ noun (高さ, 大きさ): the corpus splits off its
        // さ (大きい{大き} さ).
        if t.class == C::Noun
            && surface.len() >= 2
            && p + 1 == t.start + t.len
            && surface.last() == Some(&'さ')
        {
            return true;
        }
        let base: Vec<char> = t.base.chars().collect();
        let after = gold.iter().find(|&&(s, _)| s == p);
        // する and 来る change their first kana (し, き, こ).
        let irregular = ["する", "為る", "来る", "くる"].contains(&t.base.as_str());
        !t.reasons.is_empty()
            && (irregular || base.first() == surface.first())
            && p - t.start + 1 >= base.len()
            && after.is_some_and(|&(s, l)| kana(text(s, l)))
    } else {
        // The corpus reads one word over it.
        let Some(&(gs, gl)) = gold.iter().find(|&&(s, l)| s < p && p < s + l) else {
            return false;
        };
        let inside: Vec<&Word> = pred
            .iter()
            .filter(|w| w.start >= gs && w.start + w.len <= gs + gl)
            .collect();
        let function = kana(text(gs, gl))
            && inside.iter().all(|w| kana(text(w.start, w.len)))
            && inside
                .iter()
                .any(|w| matches!(w.class, C::Particle | C::Auxiliary));
        // A conjugated word and the kana endings after it (探して|いる,
        // 行かなければ|ならない): the corpus keeps some of those whole.
        let over: Vec<&Word> = pred
            .iter()
            .filter(|w| w.start < gs + gl && gs < w.start + w.len)
            .collect();
        let ending = over.len() > 1
            && over
                .first()
                .is_some_and(|w| w.start <= gs && !w.reasons.is_empty())
            && over.iter().skip(1).all(|w| kana(text(w.start, w.len)));
        function || ending || particle_edge(p, chars, gold, pred)
    }
}

/// Whether we split a particle off a word the corpus keeps whole at `p`
/// (と|見られている, 当面|の|間, で|は|あり): the grammar reads it, so the
/// learner is taught our boundary.
fn particle_edge(p: usize, chars: &[char], gold: &[(usize, usize)], pred: &[Word]) -> bool {
    use jmdict_core::segment::Class as C;
    let Some(&(gs, gl)) = gold.iter().find(|&&(s, l)| s < p && p < s + l) else {
        return false;
    };
    // Not a kana run the corpus reads as one function word (には).
    let whole = &chars[gs..gs + gl];
    !kana(whole)
        && pred.iter().any(|w| {
            w.start >= gs
                && w.start + w.len <= gs + gl
                && w.class == C::Particle
                && (w.start == p || w.start + w.len == p)
        })
}

/// `spans` with those meeting at a `forgiven` boundary joined.
fn join_at(
    spans: &BTreeSet<(usize, usize)>,
    forgiven: &BTreeSet<usize>,
) -> BTreeSet<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for &(s, l) in spans {
        match out.last_mut() {
            Some(last) if last.0 + last.1 == s && forgiven.contains(&s) => last.1 += l,
            _ => out.push((s, l)),
        }
    }
    out.into_iter().collect()
}

#[test]
#[ignore = "needs JMDICT_BIN (a `full` build) and examples.utf"]
fn segmentation_against_the_corpus() {
    let path = std::env::var("JMDICT_BIN").expect("set JMDICT_BIN to a full jmdict.bin");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("can't read {path}: {e}"));
    jmdict_core::init(&bytes).expect("init: is JMDICT_BIN a `full` build?");

    let corpus = corpus();
    let mut unaligned = 0;
    let mut spans = Counts::default();
    let mut bounds = Counts::default();
    let (mut entry_ok, mut perfect, mut aligned) = (0, 0, 0);
    let (mut loose_spans, mut loose_bounds, mut loose_perfect) =
        (Counts::default(), Counts::default(), 0);
    let mut conventions = 0;
    // Gold surface → how the segmenter split it, with counts.
    let mut misses: HashMap<(String, String), usize> = HashMap::new();
    let mut report = String::new();

    for (i, (sentence, b_line)) in corpus.iter().enumerate() {
        if !in_split(i) {
            continue;
        }
        let Some(gold) = align(sentence, b_line) else {
            unaligned += 1;
            continue;
        };
        aligned += 1;
        let chars: Vec<char> = sentence.chars().collect();
        let covered: Vec<bool> = {
            let mut c = vec![false; chars.len()];
            for g in &gold {
                c[g.start..g.start + g.len].fill(true);
            }
            c
        };
        // Words wholly within what the corpus skips (names, punctuation)
        // aren't scored either way.
        let words: Vec<Word> = split(sentence)
            .into_iter()
            .filter(|w| covered[w.start..w.start + w.len].iter().any(|&c| c))
            .collect();
        let pred: Vec<_> = words.iter().map(|w| (w.start, w.len, w.entry)).collect();

        let gold_spans: BTreeSet<(usize, usize)> = gold.iter().map(|g| (g.start, g.len)).collect();
        let pred_spans: BTreeSet<(usize, usize)> = pred.iter().map(|&(s, l, _)| (s, l)).collect();
        spans.gold += gold_spans.len();
        spans.pred += pred_spans.len();
        spans.both += gold_spans.intersection(&pred_spans).count();

        // Boundaries strictly inside a run of gold words: the positions
        // where a split could go either way. Punctuation edges don't count.
        let inside = |p: usize| p > 0 && p < chars.len() && covered[p - 1] && covered[p];
        let edges = |s: &BTreeSet<(usize, usize)>| -> BTreeSet<usize> {
            s.iter()
                .flat_map(|&(st, l)| [st, st + l])
                .filter(|&p| inside(p))
                .collect()
        };
        let (gb, pb) = (edges(&gold_spans), edges(&pred_spans));
        bounds.gold += gb.len();
        bounds.pred += pb.len();
        bounds.both += gb.intersection(&pb).count();
        if gb == pb {
            perfect += 1;
        }

        // The same, conventions aside: leading digits (the corpus's １００人
        // is 人 to us), and the boundaries `convention` forgives.
        let gold_trim: BTreeSet<(usize, usize)> = gold_spans
            .iter()
            .map(|&(s, l)| {
                let d = chars[s..s + l]
                    .iter()
                    .take_while(|&&c| digit(c))
                    .count()
                    .min(l - 1);
                (s + d, l - d)
            })
            .collect();
        let gold_list: Vec<(usize, usize)> = gold_trim.iter().copied().collect();
        let gb2 = edges(&gold_trim);
        // Ours too: ２人 is a word on both sides.
        let words: Vec<Word> = words
            .iter()
            .map(|w| {
                let d = chars[w.start..w.start + w.len]
                    .iter()
                    .take_while(|&&c| digit(c))
                    .count()
                    .min(w.len - 1);
                Word {
                    start: w.start + d,
                    len: w.len - d,
                    ..w.clone()
                }
            })
            .collect();
        let pred_spans: BTreeSet<(usize, usize)> = words.iter().map(|w| (w.start, w.len)).collect();
        let pb = edges(&pred_spans);
        let forgiven: BTreeSet<usize> = gb2
            .symmetric_difference(&pb)
            .copied()
            .filter(|&p| convention(p, &chars, &gold_list, &words, gb2.contains(&p)))
            .collect();
        let gold_loose = join_at(&gold_trim, &forgiven);
        let pred_loose = join_at(&pred_spans, &forgiven);
        loose_spans.gold += gold_loose.len();
        loose_spans.pred += pred_loose.len();
        loose_spans.both += gold_loose.intersection(&pred_loose).count();
        let (gb3, pb3) = (edges(&gold_loose), edges(&pred_loose));
        loose_bounds.gold += gb3.len();
        loose_bounds.pred += pb3.len();
        loose_bounds.both += gb3.intersection(&pb3).count();
        if gb3 == pb3 {
            loose_perfect += 1;
        }

        for g in &gold {
            let matched = pred.iter().find(|&&(s, l, _)| (s, l) == (g.start, g.len));
            if let Some(&(_, _, Some(e))) = matched {
                if entry_is(e, g) {
                    entry_ok += 1;
                }
                continue;
            }
            // A convention only: the word meets our split once both are
            // read conventions aside.
            let d = chars[g.start..g.start + g.len]
                .iter()
                .take_while(|&&c| digit(c))
                .count()
                .min(g.len - 1);
            let (ts, te) = (g.start + d, g.start + g.len);
            let in_loose = |spans: &BTreeSet<(usize, usize)>| {
                spans
                    .iter()
                    .find(|&&(s, l)| s <= ts && te <= s + l)
                    .copied()
            };
            if let Some(span) = in_loose(&gold_loose)
                && pred_loose.contains(&span)
            {
                conventions += 1;
                continue;
            }
            let surface: String = chars[g.start..g.start + g.len].iter().collect();
            // How the segmenter cut the stretch from this word's start to
            // its end, extended to the predicted words it overlaps.
            let end = g.start + g.len;
            let split: Vec<String> = pred
                .iter()
                .filter(|&&(s, l, _)| s < end && s + l > g.start)
                .map(|&(s, l, _)| chars[s..s + l].iter().collect())
                .collect();
            let split = if split.is_empty() {
                "(nothing)".to_owned()
            } else {
                split.join("|")
            };
            writeln!(report, "{surface}\t{split}\t{sentence}").unwrap();
            *misses.entry((surface, split)).or_default() += 1;
        }
    }

    eprintln!(
        "\n{} sentences, {aligned} aligned, {unaligned} skipped (B line doesn't match)",
        corpus.len()
    );
    eprintln!("{}", spans.line("words"));
    eprintln!("{}", bounds.line("boundaries"));
    eprintln!(
        "right entry on matched words: {:.1}%   sentences split exactly as the corpus: {:.1}%",
        entry_ok as f64 * 100.0 / spans.both.max(1) as f64,
        perfect as f64 * 100.0 / aligned.max(1) as f64
    );
    eprintln!(
        "conventions aside: words F1 {:.1}%, boundaries F1 {:.1}%, exact {:.1}% ({conventions} corpus words differ by convention only)",
        loose_spans.f1() * 100.0,
        loose_bounds.f1() * 100.0,
        loose_perfect as f64 * 100.0 / aligned.max(1) as f64
    );
    let mut top: Vec<_> = misses.into_iter().collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    eprintln!("\ncommonest disagreements (corpus word → our split):");
    for ((surface, split), n) in top.iter().take(60) {
        eprintln!("{n:6}  {surface} → {split}");
    }
    if let Ok(out) = std::env::var("SEG_REPORT") {
        std::fs::write(&out, report).unwrap();
        eprintln!("\nevery disagreement written to {out}");
    }
}

/// Why a word of a split looks misread, if it does: a kana noun or affix
/// usually written in kanji, where the same kana also reads as a
/// predicate or a function word (よい as 宵, not 良い; し as 市, not
/// the particle or する's), or a prefix nothing nominal follows (お|会い).
fn implausible(words: &[Word], i: usize, chars: &[char]) -> Option<&'static str> {
    use jmdict_core::segment::Class as C;
    use jmdict_types::ArchivedMisc;
    let w = &words[i];
    let e = w.entry?;
    let surface: String = chars[w.start..w.start + w.len].iter().collect();
    let usually_kana = e.senses.iter().any(|s| {
        s.misc
            .iter()
            .any(|m| matches!(m, ArchivedMisc::UsuallyKana))
    });
    if matches!(w.class, C::Noun | C::Prefix | C::Suffix)
        && w.reasons.is_empty()
        && kana(&chars[w.start..w.start + w.len])
        && !e.kanji_forms.is_empty()
        && !usually_kana
        && jmdict_core::lookup(&surface).iter().any(|o| {
            o.reading_forms.iter().any(|r| r.text.as_str() == surface)
                && jmdict_core::segment::classes(o)
                    .iter()
                    .any(|c| matches!(c, C::Verb | C::Adjective | C::Particle | C::Auxiliary))
        })
    {
        return Some("noun over a predicate");
    }
    if w.class == C::Prefix
        && words
            .get(i + 1)
            .is_none_or(|n| !matches!(n.class, C::Noun | C::Suffix | C::NaAdjective | C::Unknown))
    {
        return Some("stray prefix");
    }
    None
}

/// The words of the split that look misread ([`implausible`]), counted by
/// kind, spelling and entry: on the held-out tenth, or the lines of
/// `SEG_ENTRY_INPUT`. `SEG_ENTRY_REPORT=path.tsv` writes each one.
#[test]
#[ignore = "needs JMDICT_BIN (a `full` build) and examples.utf"]
fn implausible_entries() {
    let path = std::env::var("JMDICT_BIN").expect("set JMDICT_BIN to a full jmdict.bin");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("can't read {path}: {e}"));
    jmdict_core::init(&bytes).expect("init: is JMDICT_BIN a `full` build?");
    let sentences: Vec<String> = match std::env::var("SEG_ENTRY_INPUT") {
        Ok(p) => std::fs::read_to_string(&p)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect(),
        Err(_) => corpus()
            .into_iter()
            .enumerate()
            .filter(|(i, _)| i.is_multiple_of(10))
            .map(|(_, (s, _))| s)
            .collect(),
    };
    let mut counts: HashMap<(&str, String, String, String), (usize, String)> = HashMap::new();
    let mut report = String::new();
    let mut flagged = 0;
    for s in &sentences {
        let chars: Vec<char> = s.chars().collect();
        let words = split(s);
        for i in 0..words.len() {
            let Some(kind) = implausible(&words, i, &chars) else {
                continue;
            };
            let w = &words[i];
            let surface: String = chars[w.start..w.start + w.len].iter().collect();
            let head = w.entry.map_or("", |e| e.headword()).to_owned();
            let _ = writeln!(report, "{kind}\t{surface}\t{head}\t{:?}\t{s}", w.class);
            flagged += 1;
            let c = counts
                .entry((kind, surface, head, format!("{:?}", w.class)))
                .or_insert((0, s.clone()));
            c.0 += 1;
        }
    }
    eprintln!(
        "{} sentences: {flagged} implausible words ({:.1} per 100 sentences)",
        sentences.len(),
        flagged as f64 * 100.0 / sentences.len().max(1) as f64
    );
    let mut top: Vec<_> = counts.into_iter().collect();
    top.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(&b.0)));
    for ((kind, surface, head, class), (n, example)) in top.iter().take(40) {
        eprintln!("{n:5}  {kind:15} {surface} = {head} [{class}]  {example}");
    }
    if let Ok(path) = std::env::var("SEG_ENTRY_REPORT") {
        std::fs::write(&path, report).unwrap();
    }
}

/// What the corpus says of each boundary of `sentence` (`gold` its
/// words), for training: a gold boundary is required and a gold word's
/// inside forbidden, but for the boundaries [`convention`] forgives
/// against the hand-tuned lattice's split, and what the corpus skips
/// (names, punctuation), which are free.
#[cfg(feature = "train")]
fn trusted_bounds(sentence: &str, gold: &[Gold]) -> Vec<jmdict_core::segment::learned::Boundary> {
    use jmdict_core::segment::learned::Boundary;
    let chars: Vec<char> = sentence.chars().collect();
    let mut covered = vec![false; chars.len()];
    for g in gold {
        covered[g.start..g.start + g.len].fill(true);
    }
    let words: Vec<Word> =
        jmdict_core::segment::segment_with(sentence, &jmdict_core::segment::Costs::default())
            .into_iter()
            .filter(|w| covered[w.start..w.start + w.len].iter().any(|&c| c))
            .collect();
    let inside = |p: usize| p > 0 && p < chars.len() && covered[p - 1] && covered[p];
    let edges = |s: &BTreeSet<(usize, usize)>| -> BTreeSet<usize> {
        s.iter()
            .flat_map(|&(st, l)| [st, st + l])
            .filter(|&p| inside(p))
            .collect()
    };
    let gold_trim: BTreeSet<(usize, usize)> = gold
        .iter()
        .map(|g| {
            let d = chars[g.start..g.start + g.len]
                .iter()
                .take_while(|&&c| digit(c))
                .count()
                .min(g.len - 1);
            (g.start + d, g.len - d)
        })
        .collect();
    let gold_list: Vec<(usize, usize)> = gold_trim.iter().copied().collect();
    let pred_spans: BTreeSet<(usize, usize)> = words.iter().map(|w| (w.start, w.len)).collect();
    let (gb, pb) = (edges(&gold_trim), edges(&pred_spans));
    let forgiven: BTreeSet<usize> = gb
        .symmetric_difference(&pb)
        .copied()
        .filter(|&p| convention(p, &chars, &gold_list, &words, gb.contains(&p)))
        .collect();
    let mut out = vec![Boundary::Free; chars.len() + 1];
    for &(s, l) in &gold_trim {
        for (p, b) in out.iter_mut().enumerate().take(s + l).skip(s + 1) {
            if inside(p) && !forgiven.contains(&p) {
                *b = Boundary::Forbidden;
            }
        }
    }
    let ours = pb
        .difference(&gb)
        .filter(|&&p| particle_edge(p, &chars, &gold_list, &words));
    for &p in gb.difference(&forgiven).chain(ours) {
        if let Some(b) = out.get_mut(p) {
            *b = Boundary::Required;
        }
    }
    out
}

/// The examples of `data/grammar.toml`, for training: each edge of a
/// `{…}` mark the hand split also has is required, so the model doesn't
/// merge a word across a grammar point (と|見られている); the rest is
/// free. An edge inside a hand word (終わっ{て}) is left free.
#[cfg(feature = "train")]
fn grammar_examples() -> Vec<jmdict_core::segment::learned::Example> {
    use jmdict_core::segment::learned::{Boundary, Example};
    let toml = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/grammar.toml"
    ))
    .unwrap();
    let mut out = Vec::new();
    for line in toml.lines() {
        let Some(rest) = line.split_once("ja = \"").map(|(_, r)| r) else {
            continue;
        };
        let Some((marked, _)) = rest.split_once('"') else {
            continue;
        };
        let mut sentence = String::new();
        let mut edges = Vec::new();
        let mut len = 0;
        for c in marked.chars() {
            if c == '{' || c == '}' {
                edges.push(len);
            } else {
                sentence.push(c);
                len += 1;
            }
        }
        if edges.is_empty() {
            continue;
        }
        let hand: BTreeSet<usize> =
            jmdict_core::segment::segment_with(&sentence, &jmdict_core::segment::Costs::default())
                .iter()
                .flat_map(|w| [w.start, w.start + w.len])
                .collect();
        let mut bounds = vec![Boundary::Free; len + 1];
        for p in edges {
            if p > 0 && p < len && hand.contains(&p) {
                bounds[p] = Boundary::Required;
            }
        }
        out.push(Example { sentence, bounds });
    }
    out
}

/// Learns corrections to the lattice's costs from the corpus
/// (`segment::learned`), on the nine tenths `SEG_SPLIT=test` leaves out,
/// and writes them to `SEG_MODEL_OUT` (a report, which `SEG_MODEL` reads)
/// and, if set, `SEG_WEIGHTS_OUT`: `data/segment-weights.bin`, what
/// `segment` ships with.
/// `SEG_EPOCHS` (5) and `SEG_STEP` (100, cost units per update) tune it;
/// `SEG_GRAMMAR_COPIES` (1) is how many times the grammar examples count.
///
/// ```sh
/// JMDICT_BIN=… SEG_MODEL_OUT=model.tsv \
///     SEG_WEIGHTS_OUT=crates/jmdict-core/data/segment-weights.bin \
///     cargo test --release -p jmdict-core \
///     --features train --test segmentation train_segmenter -- --ignored --nocapture
/// ```
#[cfg(feature = "train")]
#[test]
#[ignore = "needs JMDICT_BIN (a `full` build) and examples.utf"]
fn train_segmenter() {
    use jmdict_core::segment::learned::{Example, Model, Settings};
    let path = std::env::var("JMDICT_BIN").expect("set JMDICT_BIN to a full jmdict.bin");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("can't read {path}: {e}"));
    jmdict_core::init(&bytes).expect("init: is JMDICT_BIN a `full` build?");
    let out = std::env::var("SEG_MODEL_OUT").expect("set SEG_MODEL_OUT");
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.to_owned());
    let settings = Settings {
        epochs: env("SEG_EPOCHS", "5").parse().unwrap(),
        step: env("SEG_STEP", "100").parse().unwrap(),
    };
    let started = std::time::Instant::now();
    let examples: Vec<Example> = corpus()
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !i.is_multiple_of(10))
        .filter_map(|(_, (sentence, b_line))| {
            let gold = align(&sentence, &b_line)?;
            let bounds = trusted_bounds(&sentence, &gold);
            Some(Example { sentence, bounds })
        })
        .collect();
    let mut examples = examples;
    let grammar = grammar_examples();
    eprintln!(
        "{} training sentences, {} grammar examples ({:.0?})",
        examples.len(),
        grammar.len(),
        started.elapsed()
    );
    let copies: usize = env("SEG_GRAMMAR_COPIES", "1").parse().unwrap();
    for _ in 0..copies {
        examples.extend(grammar_examples());
    }
    let model = Model::train(&examples, &settings, |e| {
        eprintln!(
            "epoch {}: {} of {} broke a constraint, {} unreachable ({:.0?})",
            e.epoch,
            e.wrong,
            e.seen,
            e.unreachable,
            started.elapsed()
        );
    });
    let tsv = model.to_tsv();
    eprintln!("\nlargest weights:");
    for line in tsv.lines().take(40) {
        eprintln!("  {}", line.split_once('\t').map_or(line, |(_, r)| r));
    }
    std::fs::write(&out, tsv).unwrap();
    eprintln!("\nweights written to {out}");
    if let Ok(bin) = std::env::var("SEG_WEIGHTS_OUT") {
        std::fs::write(&bin, model.to_bin()).unwrap();
        eprintln!("binary weights written to {bin}");
    }
}

/// A blind comparison of the hand-tuned lattice and a learned model
/// (`SEG_MODEL`): `SEG_AB_N` (100) random held-out sentences where they
/// split differently, each with the two splits as 1 and 2 in random order,
/// to judge by hand; which is which goes to `SEG_AB_KEY`.
#[cfg(feature = "train")]
#[test]
#[ignore = "needs JMDICT_BIN, examples.utf and SEG_MODEL"]
fn seg_ab() {
    let path = std::env::var("JMDICT_BIN").expect("set JMDICT_BIN");
    jmdict_core::init(&std::fs::read(&path).unwrap()).unwrap();
    let model = model().expect("set SEG_MODEL");
    let n: usize = std::env::var("SEG_AB_N")
        .unwrap_or_else(|_| "100".into())
        .parse()
        .unwrap();
    let key_path = std::env::var("SEG_AB_KEY").expect("set SEG_AB_KEY");
    let text = std::fs::read_to_string(
        std::env::var("EXAMPLES_UTF")
            .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples.utf").into()),
    )
    .unwrap();
    // Held-out sentences with their translation.
    let pairs: Vec<(String, String)> = text
        .lines()
        .filter_map(|l| l.strip_prefix("A: "))
        .map(|a| {
            let mut f = a.split('\t');
            let ja = f.next().unwrap_or_default().to_owned();
            let en = f.next().unwrap_or_default();
            (ja, en.split("#ID").next().unwrap_or_default().to_owned())
        })
        .enumerate()
        .filter(|(i, _)| i.is_multiple_of(10))
        .map(|(_, p)| p)
        .collect();
    let show = |s: &str, words: &[Word]| -> String {
        let chars: Vec<char> = s.chars().collect();
        words
            .iter()
            .map(|w| chars[w.start..w.start + w.len].iter().collect::<String>())
            .collect::<Vec<_>>()
            .join("|")
    };
    let costs = jmdict_core::segment::Costs::default();
    let mut differ = Vec::new();
    for (ja, en) in &pairs {
        let a = show(ja, &jmdict_core::segment::segment_with(ja, &costs));
        let b = show(ja, &model.segment_with(ja, &costs));
        if a != b {
            differ.push((ja.clone(), en.clone(), a, b));
        }
    }
    eprintln!(
        "{} of {} held-out sentences split differently",
        differ.len(),
        pairs.len()
    );
    // A fixed shuffle, then the first n; the order of each pair from it too.
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for i in (1..differ.len()).rev() {
        let j = (next() % (i as u64 + 1)) as usize;
        differ.swap(i, j);
    }
    let mut key = String::new();
    for (k, (ja, en, hand, learned)) in differ.iter().take(n).enumerate() {
        let swap = next() % 2 == 1;
        let (one, two) = if swap {
            (learned, hand)
        } else {
            (hand, learned)
        };
        eprintln!("#{k} {ja}\n   en: {en}\n   1: {one}\n   2: {two}");
        key.push_str(&format!(
            "{k}\t{}\n",
            if swap { "1=learned" } else { "1=hand" }
        ));
    }
    std::fs::write(&key_path, key).unwrap();
}

#[test]
#[ignore = "debug: SEG_WORDS=彼の,では cargo test … seg_debug -- --ignored --nocapture"]
fn seg_debug() {
    let path = std::env::var("JMDICT_BIN").expect("set JMDICT_BIN");
    jmdict_core::init(&std::fs::read(&path).unwrap()).unwrap();
    for w in std::env::var("SEG_WORDS").unwrap_or_default().split(',') {
        for e in jmdict_core::lookup(w) {
            let pos = format!("{:?}", jmdict_core::segment::classes(e));
            let pri = |t: &str| {
                e.kanji_forms
                    .iter()
                    .find(|k| k.text.as_str() == t)
                    .map(|k| k.priorities.len())
                    .or_else(|| {
                        e.reading_forms
                            .iter()
                            .find(|r| r.text.as_str() == t)
                            .map(|r| r.priorities.len())
                    })
            };
            eprintln!("{w}: {} pri={:?} {pos}", e.headword(), pri(w));
        }
    }
    // SEG_AT=文:3 lists the candidates at char 3 of 文, with their costs.
    for spec in std::env::var("SEG_AT").unwrap_or_default().split(',') {
        let Some((s, at)) = spec.rsplit_once(':') else {
            continue;
        };
        let at: usize = at.parse().unwrap();
        let costs = jmdict_core::segment::Costs::default()
            .with(&std::env::var("SEG_COSTS").unwrap_or_default())
            .unwrap();
        let mut c = jmdict_core::segment::candidates_at(s, at, &costs);
        c.sort_by_key(|x| (x.len, x.cost));
        for x in c {
            let t: String = s.chars().skip(at).take(x.len).collect();
            eprintln!("{s}@{at} {t} {} {:?} {}", x.headword, x.class, x.cost);
        }
    }
    for s in std::env::var("SEG_SENTENCES")
        .unwrap_or_default()
        .split(',')
    {
        let costs = jmdict_core::segment::Costs::default()
            .with(&std::env::var("SEG_COSTS").unwrap_or_default())
            .unwrap();
        let show = |words: &[Word]| -> String {
            words
                .iter()
                .map(|w| {
                    let t: String = s.chars().skip(w.start).take(w.len).collect();
                    format!("{t}[{:?}]", w.class)
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        // What ships (the learned weights on the costs), then the hand
        // costs alone when they split otherwise.
        let shipped = show(&jmdict_core::segment::learned::builtin().segment_with(s, &costs));
        let hand = show(&jmdict_core::segment::segment_with(s, &costs));
        eprintln!("{shipped}");
        if hand != shipped {
            eprintln!("  hand costs alone: {hand}");
        }
    }
}
