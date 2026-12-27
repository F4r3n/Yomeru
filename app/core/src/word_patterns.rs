//! The particle a word takes, in short patterns for the back of its card
//! (試験に合格する, "pass an exam"), and the same particle in the word's
//! examples. From `data/word-particles.tsv`, written by hand and turned into
//! a table by `build.rs`, which fails the build on a malformed line.

use examples_types::ExampleEntry;

/// One way a word is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordPattern {
    pub parts: &'static [Part],
    pub meaning: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Text(&'static str),
    /// The particles that fit here, the more usual one first.
    Particles(&'static [&'static str]),
}

// PATTERNS: &[(u32, &[WordPattern])], sorted by entry id.
include!(concat!(env!("OUT_DIR"), "/word_patterns.rs"));

/// Ends of a text whose に or と isn't a noun's particle, or marks a time
/// (一緒に会う, 八時に着く), and whose が may mark who, not what (彼がわかる).
const NOT_A_NOUN: &[&str] = &[
    "一緒に",
    "本当に",
    "非常に",
    "特に",
    "完全に",
    "簡単に",
    "直ちに",
    "直に",
    "常に",
    "既に",
    "次々と",
    "次に",
    "先に",
    "大いに",
    "急に",
    "偶然に",
    "時に",
    "半に",
    "分に",
    "日に",
    "月に",
    "年に",
    "曜に",
    "週に",
    "朝に",
    "夜に",
    "晩に",
    "前に",
    "後に",
    "間に",
    "度に",
    "ために",
    "ように",
    "ずに",
    "正午に",
    "どんなに",
    "私が",
    "僕が",
    "俺が",
    "君が",
    "彼が",
    "彼女が",
    "あなたが",
    "誰が",
    "たちが",
    "達が",
    "人が",
    "さんが",
];

impl WordPattern {
    /// The particles right before the word, and the text before them: the
    /// ones an example can be checked for.
    fn last_particles(&self) -> Option<(&'static str, &'static [&'static str])> {
        let at = self
            .parts
            .iter()
            .rposition(|p| matches!(p, Part::Particles(_)))?;
        let noun = match at.checked_sub(1).and_then(|i| self.parts.get(i)) {
            Some(Part::Text(t)) => t,
            _ => "",
        };
        match self.parts.get(at) {
            Some(Part::Particles(ps)) => Some((noun, ps)),
            _ => None,
        }
    }

    /// The particle `before`, the text up to the word, ends on. None before
    /// a passive, whose に marks who did it (先生に怒られた, not 彼に怒る):
    /// `after` is the text from the word on.
    fn particle_in(&self, before: &str, after: &str) -> Option<&'static str> {
        if NOT_A_NOUN.iter().any(|w| before.ends_with(w)) {
            return None;
        }
        // 触れる and 恵まれる are written like passives.
        let plain = matches!(self.parts.last(), Some(Part::Text(t)) if !t.contains("れ"));
        if plain && is_passive(after) {
            return None;
        }
        let (_, particles) = self.last_particles()?;
        particles.iter().copied().find(|p| before.ends_with(p))
    }

    /// Whether `before` ends on this pattern's own noun and particle.
    fn exactly_in(&self, before: &str, after: &str) -> bool {
        self.last_particles().is_some_and(|(noun, _)| {
            self.particle_in(before, after)
                .and_then(|p| before.strip_suffix(p))
                .is_some_and(|b| b.ends_with(noun))
        })
    }
}

/// Whether the word `after` starts with is passive (怒られた, 影響される).
fn is_passive(after: &str) -> bool {
    const LONGEST: usize = 6;
    const ENDINGS: [&str; 6] = ["られ", "され", "われ", "かれ", "まれ", "たれ"];
    let word: String = after.chars().take(LONGEST).collect();
    ENDINGS.iter().any(|e| word.contains(e))
}

/// The patterns of the JMdict entry `seq`, in the order to show them; none
/// for most words.
pub fn patterns_of(seq: u32) -> &'static [WordPattern] {
    PATTERNS
        .binary_search_by_key(&seq, |&(s, _)| s)
        .ok()
        .and_then(|i| PATTERNS.get(i))
        .map_or(&[], |&(_, p)| p)
}

/// The particle one of `patterns` has that `before`, an example's text up to
/// the word, ends on; `after` is its text from the word on.
pub fn particle_before(
    patterns: &[WordPattern],
    before: &str,
    after: &str,
) -> Option<&'static str> {
    patterns.iter().find_map(|p| p.particle_in(before, after))
}

/// The text of `ex` up to the word, where the build marked it, and from it.
fn around_word(ex: &ExampleEntry) -> (&str, &str) {
    let end = ex
        .mark
        .and_then(|(start, _)| ex.japanese.char_indices().nth(start as usize))
        .map_or(0, |(i, _)| i);
    ex.japanese.split_at_checked(end).unwrap_or_default()
}

/// `examples` with, first, one showing each of `patterns` (its own noun if
/// there is one, else its particle); the others keep their order.
pub fn patterns_first(
    patterns: &[WordPattern],
    mut examples: Vec<ExampleEntry>,
) -> Vec<ExampleEntry> {
    let mut first = Vec::new();
    for p in patterns {
        let at = examples
            .iter()
            .position(|e| {
                let (b, a) = around_word(e);
                p.exactly_in(b, a)
            })
            .or_else(|| {
                examples.iter().position(|e| {
                    let (b, a) = around_word(e);
                    p.particle_in(b, a).is_some()
                })
            });
        if let Some(i) = at {
            first.push(examples.remove(i));
        }
    }
    first.append(&mut examples);
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    const AU: u32 = 1198180; // 会う
    const GOUKAKU: u32 = 1284600; // 合格

    fn example(before: &str, word: &str) -> ExampleEntry {
        ExampleEntry {
            japanese: format!("{before}{word}。"),
            english: String::new(),
            mark: Some((before.chars().count() as u32, word.chars().count() as u32)),
        }
    }

    #[test]
    fn a_word_has_its_patterns_in_order() {
        assert_eq!(
            patterns_of(GOUKAKU),
            [WordPattern {
                parts: &[
                    Part::Text("試験"),
                    Part::Particles(&["に"]),
                    Part::Text("合格する"),
                ],
                meaning: "pass an exam",
            }]
        );
        let au: Vec<_> = patterns_of(AU).iter().map(|p| p.parts[1]).collect();
        assert_eq!(au, [Part::Particles(&["に"]), Part::Particles(&["と"])]);
        assert!(patterns_of(1).is_empty());
    }

    #[test]
    fn finds_the_particle_before_the_word() {
        let au = patterns_of(AU);
        assert_eq!(particle_before(au, "私は彼に", ""), Some("に"));
        assert_eq!(particle_before(au, "私は彼と", ""), Some("と"));
        assert_eq!(particle_before(au, "私は彼には", ""), None);
        assert_eq!(particle_before(au, "また一緒に", ""), None);
        assert_eq!(particle_before(au, "八時に", ""), None);
        assert_eq!(particle_before(au, "", ""), None);
        // わかる: what is understood, not who does.
        let wakaru = patterns_of(1606560);
        assert_eq!(particle_before(wakaru, "君は英語が", ""), Some("が"));
        assert_eq!(particle_before(wakaru, "それは彼が", ""), None);
        // 怒る: に marks who got angry in the passive.
        let okoru = patterns_of(1445690);
        assert_eq!(
            particle_before(okoru, "私は彼に", "怒っている。"),
            Some("に")
        );
        assert_eq!(particle_before(okoru, "私は先生に", "怒られた。"), None);
        let megumareru = patterns_of(1611980);
        assert_eq!(
            particle_before(megumareru, "健康に", "恵まれている。"),
            Some("に")
        );
    }

    #[test]
    fn examples_of_each_pattern_come_first() {
        let list = vec![
            example("また", "会おう"),
            example("彼に", "会った"),
            example("彼女と", "会った"),
            example("昔の友達に", "会った"),
        ];
        let sorted = patterns_first(patterns_of(AU), list.clone());
        let order: Vec<_> = sorted.iter().map(|e| e.japanese.as_str()).collect();
        assert_eq!(
            order,
            [
                "昔の友達に会った。",
                "彼女と会った。",
                "また会おう。",
                "彼に会った。"
            ]
        );
        // A word without patterns: as they came.
        assert_eq!(patterns_first(&[], list.clone()), list);
    }
}
