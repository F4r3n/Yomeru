//! `data/grammar.toml` → `grammar.bin`, at build time (`cargo xtask
//! build-grammar`). The TOML's header comment documents its fields; the
//! grammar-points skill's `check.py` checks the content, this checks what
//! the lookups rely on.

use std::collections::{HashMap, HashSet};

use anyhow::{Context, bail};
use serde::Deserialize;

use crate::PointId;
use crate::format;
use crate::types::{
    After, AnswerCheck, Example, GrammarEntry, Inflection, Jlpt, Mood, Related, SecondHalf,
    Variety, parse_marked,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    /// The `seq` the next new entry takes.
    next_seq: u32,
    point: Vec<Point>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Point {
    id: String,
    seq: u32,
    pattern: String,
    /// The name shown instead of the pattern.
    #[serde(default)]
    title: String,
    /// The pattern in kana, when it has kanji.
    #[serde(default)]
    reading: String,
    /// Words a generic pattern stands for, shown under it.
    #[serde(default)]
    covers: Vec<String>,
    #[serde(default)]
    forms: Vec<String>,
    jlpt: Jlpt,
    /// Kansai or slang, listed apart from the levels.
    #[serde(default)]
    variety: Option<Variety>,
    /// Place in the level's study order.
    rank: u32,
    meaning: String,
    formation: Vec<String>,
    explanation: String,
    #[serde(default)]
    notes: RawNotes,
    #[serde(default)]
    related: Vec<String>,
    #[serde(default)]
    homographs: Vec<String>,
    examples: Vec<RawExample>,
    #[serde(default = "yes")]
    hover: bool,

    check: Option<RawCheck>,
    /// Deinflection reasons a word showing the point carries (`adverbial`),
    /// for the sentence breakdown.
    #[serde(default)]
    reads: Vec<String>,
    /// Kinds of word the point comes after (`masu-stem`), for the sentence
    /// breakdown.
    #[serde(default)]
    after: Vec<After>,
    /// Whether the point ends a sentence, for the sentence breakdown.
    #[serde(default, rename = "final")]
    ends: bool,
    /// Whether the point never ends a sentence, for the sentence breakdown.
    #[serde(default)]
    continues: bool,
    /// Whether the point's に is never before する/なる, for the sentence
    /// breakdown.
    #[serde(default)]
    no_suru: bool,
    /// Whether the point's と never quotes, for the sentence breakdown.
    #[serde(default)]
    no_quote: bool,
    /// Whether the point is the と of a quote, for the sentence breakdown.
    #[serde(default)]
    quote: bool,
    /// Whether the point is never before a particle, for the sentence
    /// breakdown.
    #[serde(default)]
    no_particle: bool,
    /// Whether the point also ends a word, for the sentence breakdown.
    #[serde(default)]
    suffix: bool,
    /// Whether the point also opens a word, for the sentence breakdown.
    #[serde(default)]
    prefix: bool,
    /// The glosses a word holding the point must have, for the sentence
    /// breakdown.
    #[serde(default)]
    inside_glosses: Vec<String>,
    /// What the clause after the point can't be, for the answer check.
    second_half: Option<RawSecondHalf>,
    /// Plain sentences that misuse the point, which the check must see.
    #[serde(default)]
    wrong: Vec<String>,
}

/// `second_half = { not = ["request"], use = "tara" }`, or
/// `{ same_subject = true }`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSecondHalf {
    #[serde(default)]
    not: Vec<Mood>,
    #[serde(default)]
    same_subject: bool,
    #[serde(rename = "use")]
    instead: Option<String>,
}

/// `check = "self"` or `check = { inflection = ["causative"] }`; left out,
/// the forms are searched.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawCheck {
    Word(String),
    Inflection { inflection: Vec<String> },
}

/// `notes = """…"""` for one paragraph, or `notes = ["…", "…"]` for a
/// list of short notes.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawNotes {
    One(String),
    Many(Vec<String>),
}

impl Default for RawNotes {
    fn default() -> Self {
        Self::Many(Vec::new())
    }
}

impl RawNotes {
    fn into_vec(self) -> Vec<String> {
        let notes = match self {
            Self::One(note) => vec![note],
            Self::Many(notes) => notes,
        };
        notes
            .iter()
            .map(|n| n.trim())
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawExample {
    ja: String,
    en: String,
    tatoeba: Option<String>,
    source: Option<String>,
    /// `y<n>`, on our own sentences only: their key within the entry.
    id: Option<String>,
    #[serde(default)]
    also: Vec<String>,
    say: Option<String>,
    word: Option<String>,
}

/// An example's `also`: plain sentences, each written once and none the
/// example's own sentence (spaces aside).
fn check_also(id: &str, ja: &str, also: Vec<String>) -> anyhow::Result<Vec<String>> {
    let squeeze = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let mut seen: HashSet<String> = HashSet::from([squeeze(ja)]);
    for alt in &also {
        if alt.contains(['{', '}']) {
            bail!("{id}: `also` sentences are plain, no {{…}} mark: {alt}");
        }
        let s = squeeze(alt);
        if s.is_empty() {
            bail!("{id}: an empty `also` sentence on: {ja}");
        }
        if !seen.insert(s) {
            bail!("{id}: {alt} is the example or another `also` again");
        }
    }
    Ok(also)
}

/// What [`compile`] produced.
pub struct Compiled {
    /// The `grammar.bin` bytes.
    pub bytes: Vec<u8>,
    pub entries: usize,
    /// Related ids that aren't entries yet: left out of the links.
    pub warnings: Vec<String>,
}

/// Parses `data/grammar.toml` and writes `grammar.bin`. Fails on anything a
/// lookup would get wrong: duplicate ids or `seq` numbers, a bad `{…}` mark,
/// a spelling two entries share without naming each other homographs.
pub fn compile(toml_text: &str) -> anyhow::Result<Compiled> {
    let file: File = toml::from_str(toml_text).context("parsing grammar.toml")?;
    let mut warnings = Vec::new();

    let mut ids: HashSet<&str> = HashSet::new();
    let mut seqs: HashMap<u32, &str> = HashMap::new();
    for p in &file.point {
        let slug = !p.id.is_empty()
            && p.id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !slug {
            bail!("{}: id must be a lowercase ASCII slug", p.id);
        }
        if !ids.insert(&p.id) {
            bail!("{}: duplicate id", p.id);
        }
        // Review cards key on this number. `next_seq` only goes up, so a
        // number below it that no entry has belonged to a removed one and
        // stays unused.
        if p.seq == 0 || p.seq >= file.next_seq {
            bail!(
                "{}: seq {} must be from 1 to next_seq - 1 ({}): a new entry takes next_seq and raises it",
                p.id,
                p.seq,
                file.next_seq - 1
            );
        }
        if let Some(other) = seqs.insert(p.seq, &p.id) {
            bail!("{}: seq {} is already {other}'s", p.id, p.seq);
        }
        if p.pattern.trim().is_empty() || p.meaning.trim().is_empty() {
            bail!("{}: empty pattern or meaning", p.id);
        }
        check_reading(p)?;
        if p.covers.iter().any(|w| w.trim().is_empty()) {
            bail!("{}: an empty word in covers", p.id);
        }
    }

    // A spelling belongs to one entry, or to entries that are each other's
    // homographs.
    let mut owners: HashMap<&str, Vec<&Point>> = HashMap::new();
    for p in &file.point {
        let keys: HashSet<&str> = std::iter::once(p.pattern.as_str())
            .chain(p.forms.iter().map(String::as_str))
            .collect();
        for key in keys {
            owners.entry(key).or_default().push(p);
        }
        for h in &p.homographs {
            let Some(other) = file.point.iter().find(|o| &o.id == h) else {
                bail!("{}: homograph {h} is not an entry", p.id);
            };
            if !other.homographs.contains(&p.id) {
                bail!("{}: homograph {h} doesn't name it back", p.id);
            }
        }
    }
    for (key, ps) in &owners {
        for (i, a) in ps.iter().enumerate() {
            for b in ps.iter().skip(i + 1) {
                if !a.homographs.contains(&b.id) {
                    bail!(
                        "{} and {} both spell {key}: name each other in homographs",
                        a.id,
                        b.id
                    );
                }
            }
        }
    }

    // Every id names a `PointId`, generated from grammar.toml itself:
    // one it lacks is an id this build of the code doesn't know.
    let point_id = |id: &str| {
        PointId::parse(id).with_context(|| {
            format!("{id} is no PointId: rebuild grammar-core after editing grammar.toml")
        })
    };
    let related_to: HashMap<String, Related> = file
        .point
        .iter()
        .map(|p| {
            let related = Related {
                id: point_id(&p.id)?,
                pattern: p.pattern.clone(),
                title: p.title.clone(),
            };
            Ok((p.id.clone(), related))
        })
        .collect::<anyhow::Result<_>>()?;
    let mut entries = Vec::with_capacity(file.point.len());
    for p in file.point {
        let mut examples = Vec::with_capacity(p.examples.len());
        let mut keys: HashSet<String> = HashSet::new();
        for ex in p.examples {
            let ja = parse_marked(&ex.ja).with_context(|| {
                format!("{}: mark the pattern once with {{…}}: {}", p.id, ex.ja)
            })?;
            // Reports and verdicts point at an example by its key, so a key
            // names one example of the entry. Our own sentences have no
            // corpus id: they carry `y<n>`, a number never given again
            // within the entry.
            let (tatoeba, key) = match (ex.tatoeba, ex.source.as_deref(), ex.id) {
                (Some(pair), None, None) => (pair.clone(), pair),
                (None, Some("yomeru"), Some(id)) => {
                    let numbered = id.strip_prefix('y').is_some_and(|n| {
                        !n.is_empty()
                            && !n.starts_with('0')
                            && n.bytes().all(|b| b.is_ascii_digit())
                    });
                    if !numbered {
                        bail!("{}: example id {id:?} must be y1, y2…: {}", p.id, ex.ja);
                    }
                    (String::new(), id)
                }
                (None, Some("yomeru"), None) => {
                    bail!("{}: our own example needs id = \"y<n>\": {}", p.id, ex.ja)
                }
                (_, _, Some(_)) => bail!(
                    "{}: only our own examples take an id, a Tatoeba one is keyed by its pair: {}",
                    p.id,
                    ex.ja
                ),
                _ => bail!(
                    "{}: an example has either `tatoeba` or source = \"yomeru\": {}",
                    p.id,
                    ex.ja
                ),
            };
            if !keys.insert(key.clone()) {
                bail!("{}: two examples are keyed {key}", p.id);
            }
            let plain = crate::types::plain(&ja);
            let also = check_also(&p.id, &plain, ex.also)?;
            let say = match ex.say {
                Some(s) if s.trim().is_empty() || s.contains(['{', '}']) => {
                    bail!("{}: `say` is the plain text to speak: {}", p.id, ex.ja)
                }
                Some(s) => s,
                None => String::new(),
            };
            let word = ex.word.unwrap_or_default();
            let before = ja
                .iter()
                .position(|s| matches!(s, crate::Span::Highlight { .. }))
                .and_then(|at| ja.get(..at))
                .map(crate::types::plain)
                .unwrap_or_default();
            if !word.is_empty() && crate::stem_before(&word, &before).is_none() {
                bail!(
                    "{}: no form of `word` {word} right before the mark: {}",
                    p.id,
                    ex.ja
                );
            }
            let spoken = if say.is_empty() { &plain } else { &say };
            let audio = crate::audio::file_name(crate::audio::voice(examples.len()), spoken);
            examples.push(Example {
                ja,
                en: ex.en,
                tatoeba,
                key,
                also,
                say,
                word,
                audio,
            });
        }
        let check = match p.check {
            None => AnswerCheck::Forms,
            Some(RawCheck::Word(w)) if w == "self" => AnswerCheck::SelfGraded,
            Some(RawCheck::Word(w)) => bail!(
                "{}: check = {w:?}: write \"self\" or {{ inflection = [...] }}",
                p.id
            ),
            Some(RawCheck::Inflection { inflection }) => {
                if inflection.is_empty() {
                    bail!("{}: check.inflection names no form", p.id);
                }
                let mut forms = Vec::with_capacity(inflection.len());
                for name in inflection {
                    let Some(form) = Inflection::ALL.into_iter().find(|f| f.as_str() == name)
                    else {
                        let known: Vec<&str> = Inflection::ALL.iter().map(|f| f.as_str()).collect();
                        bail!(
                            "{}: unknown inflection {name:?}, one of {}",
                            p.id,
                            known.join(", ")
                        );
                    };
                    forms.push(form);
                }
                AnswerCheck::Inflection { forms }
            }
        };
        for name in &p.reads {
            if deinflect::Reason::from_name(name).is_none() {
                let known: Vec<&str> = deinflect::Reason::ALL.iter().map(|r| r.name()).collect();
                bail!("{}: reads {name:?}, not one of {}", p.id, known.join(", "));
            }
        }
        let second_half = match p.second_half {
            None => None,
            Some(rule) if rule.not.is_empty() && !rule.same_subject => {
                bail!("{}: second_half rules out nothing", p.id)
            }
            Some(rule) => Some(SecondHalf {
                not: rule.not,
                same_subject: rule.same_subject,
                instead: match rule.instead {
                    None => None,
                    Some(id) => Some(
                        related_to
                            .get(&id)
                            .with_context(|| format!("{}: second_half uses {id}, no entry", p.id))?
                            .clone(),
                    ),
                },
            }),
        };
        if !p.wrong.is_empty() && second_half.is_none() {
            bail!(
                "{}: wrong sentences, and no rule (second_half) they break",
                p.id
            );
        }
        if let Some(s) = p.wrong.iter().find(|s| s.contains(['{', '}', '×'])) {
            bail!("{}: `wrong` sentences are plain: {s}", p.id);
        }
        if p.ends && p.continues {
            bail!("{}: final and continues both set", p.id);
        }
        let id = point_id(&p.id)?;
        let homographs = p
            .homographs
            .iter()
            .map(|h| point_id(h).with_context(|| format!("{}: homographs", p.id)))
            .collect::<anyhow::Result<Vec<_>>>()?;
        let mut related = Vec::with_capacity(p.related.len());
        for r in p.related {
            match related_to.get(&r) {
                Some(point) => related.push(point.clone()),
                None => warnings.push(format!("{}: related {r} isn't written yet", p.id)),
            }
        }
        entries.push(GrammarEntry {
            id,
            seq: p.seq,
            pattern: p.pattern,
            title: p.title,
            reading: p.reading,
            covers: p.covers,
            forms: p.forms,
            jlpt: p.jlpt,
            variety: p.variety,
            rank: p.rank,
            meaning: p.meaning,
            formation: p.formation,
            explanation: p.explanation.trim().to_owned(),
            notes: p.notes.into_vec(),
            related,
            homographs,
            examples,
            hover: p.hover,
            check,
            reads: p.reads,
            after: p.after,
            ends: p.ends,
            continues: p.continues,
            no_suru: p.no_suru,
            no_quote: p.no_quote,
            quote: p.quote,
            no_particle: p.no_particle,
            suffix: p.suffix,
            prefix: p.prefix,
            inside_glosses: p.inside_glosses,
            second_half,
            wrong: p.wrong,
        });
    }

    let bytes = format::write(&entries)?;
    Ok(Compiled {
        bytes,
        entries: entries.len(),
        warnings,
    })
}

fn is_kanji(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '々')
}

/// A pattern with kanji has a kana reading, and one without has none. The
/// reading keeps the pattern's kana as written: each kanji run reads as
/// one or more kana (前に → まえに); a reading joining two (じゅう・ちゅう)
/// is checked as a whole only for having no kanji.
fn check_reading(p: &Point) -> anyhow::Result<()> {
    let has_kanji = p.pattern.chars().any(is_kanji);
    if !has_kanji {
        if !p.reading.is_empty() {
            bail!(
                "{}: reading without kanji in the pattern {}",
                p.id,
                p.pattern
            );
        }
        return Ok(());
    }
    if p.reading.is_empty() {
        bail!(
            "{}: the pattern {} has kanji: give its reading",
            p.id,
            p.pattern
        );
    }
    if p.reading.chars().any(is_kanji) {
        bail!("{}: reading {} has kanji", p.id, p.reading);
    }
    if !p.reading.contains('・') && !fits(&p.pattern, &p.reading) {
        bail!(
            "{}: reading {} doesn't fit the pattern {}",
            p.id,
            p.reading,
            p.pattern
        );
    }
    Ok(())
}

/// Whether `reading` spells `pattern` with each kanji run read as at least
/// one kana.
fn fits(pattern: &str, reading: &str) -> bool {
    let Some(c) = pattern.chars().next() else {
        return reading.is_empty();
    };
    if !is_kanji(c) {
        return match (pattern.strip_prefix(c), reading.strip_prefix(c)) {
            (Some(rest), Some(tail)) => fits(rest, tail),
            _ => false,
        };
    }
    let rest = pattern.trim_start_matches(is_kanji);
    reading
        .char_indices()
        .skip(1)
        .map(|(i, _)| i)
        .chain([reading.len()])
        .filter_map(|n| reading.split_at_checked(n))
        .any(|(read, tail)| !read.contains(['〜', '・']) && fits(rest, tail))
}
