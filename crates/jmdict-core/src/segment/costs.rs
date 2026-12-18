//! What each trait of a reading costs.

use jmdict_types::{ArchivedFreqKind, ArchivedWordEntry};

use super::*;

/// What each trait of a reading costs; lower is likelier. Every word pays
/// `word`, so fewer, longer words win unless they are rarer. Tuned against
/// the corpus by `tests/segmentation.rs` (`SEG_COSTS` overrides them).
#[derive(Debug, Clone)]
pub struct Costs {
    pub word: i32,
    /// Per sense before the one a class comes from: 歯 (noun) is は's later
    /// reading, after the particle.
    pub later_sense: i32,
    /// The form read has a frequency tag, but not a top one: news2, ichi2,
    /// gai2, or the rarest nf band (nf48; nf01 costs a 48th of it).
    pub some_freq: i32,
    /// The form read has no frequency tag.
    pub no_freq: i32,
    /// Kana text read as a word usually written in kanji: は as 歯.
    pub kana_for_kanji: i32,
    /// A lone kana that isn't a particle, auxiliary or affix.
    pub lone_kana: i32,
    /// One char no word covers.
    pub unknown_char: i32,
    /// A katakana run no word covers, read as one name or loanword.
    pub unknown_katakana: i32,
    /// Kanji no word covers before an honorific, read as one name (田中さん).
    pub unknown_name: i32,
    /// An expression (それは, という): a breakdown would rather show its
    /// words, and the grammar layer names the pattern.
    pub expression: i32,
    /// An expression of kanji and particles, a phrase its words make up
    /// (と言う, 雨が降る): one word in JMdict, words to a learner.
    pub phrase: i32,
    /// A conjunction or interjection inside a clause: では after a noun is
    /// で|は.
    pub mid_conjunction: i32,
    /// A clause opening on a particle, auxiliary or suffix.
    pub clause_open: i32,
    pub particle_particle: i32,
    /// A word right after an interjection, with no punctuation between:
    /// 今日は家で is 今日|は, not the greeting.
    pub after_interjection: i32,
    /// Two nouns side by side: often one compound read in two.
    pub noun_noun: i32,
    /// An affix not where it attaches: a suffix after anything but a noun,
    /// a prefix before anything but a noun.
    pub stray_affix: i32,
    /// Text that is none of the entry's spellings, found only because the
    /// index folds kana: があ for ガー.
    pub kana_mismatch: i32,
    /// A kana content word without a top frequency tag opening on a
    /// particle's kana right after a noun or particle: は|どう read as
    /// 波動, は|めった, が|あ. (とても, もう are common: no cost.)
    pub particle_head: i32,
    /// The share, in percent, of the frequency cost one-kana particles and
    /// auxiliaries pay: JMdict tags few of them (ん, ぬ), common as they
    /// are.
    pub function_freq_percent: i32,
    /// A verb form only the lattice reads (the bare ます-stem, ん, ねば):
    /// where a noun is written the same (休み), the noun is likelier.
    pub extra_form: i32,
    /// An imperative that doesn't end its sentence (see [`mid_imperative`]).
    pub mid_imperative: i32,
    /// A conjugated form spelled in kana of a verb written in kanji: it
    /// ties with a plain kana word of the same span, which is likelier
    /// (さっそう is 颯爽, not 察す's volitional).
    pub conjugated_kana: i32,
    /// A verb's potential where another verb is spelled the same in a form
    /// of its own: 切り抜けた is 切り抜ける's past more than 切り抜く's
    /// potential.
    pub shadowed_potential: i32,
}

impl Default for Costs {
    fn default() -> Self {
        Self {
            word: 1000,
            later_sense: 100,
            some_freq: 500,
            no_freq: 1200,
            kana_for_kanji: 1000,
            lone_kana: 1500,
            unknown_char: 4000,
            unknown_katakana: 2500,
            unknown_name: 1500,
            expression: 0,
            phrase: 700,
            mid_conjunction: 600,
            clause_open: 800,
            particle_particle: 100,
            after_interjection: 1200,
            noun_noun: 300,
            stray_affix: 700,
            kana_mismatch: 1500,
            particle_head: 1000,
            function_freq_percent: 50,
            extra_form: 600,
            mid_imperative: 500,
            conjugated_kana: 100,
            shadowed_potential: 100,
        }
    }
}

impl Costs {
    /// `self` with the `name=value` pairs of `spec` (comma-separated) set.
    pub fn with(mut self, spec: &str) -> Result<Self, String> {
        for pair in spec.split(',').filter(|p| !p.trim().is_empty()) {
            let (k, v) = pair
                .split_once('=')
                .ok_or_else(|| format!("not name=value: {pair}"))?;
            let v: i32 = v.trim().parse().map_err(|e| format!("{pair}: {e}"))?;
            let slot = match k.trim() {
                "word" => &mut self.word,
                "later_sense" => &mut self.later_sense,
                "some_freq" => &mut self.some_freq,
                "no_freq" => &mut self.no_freq,
                "kana_for_kanji" => &mut self.kana_for_kanji,
                "lone_kana" => &mut self.lone_kana,
                "unknown_char" => &mut self.unknown_char,
                "unknown_katakana" => &mut self.unknown_katakana,
                "unknown_name" => &mut self.unknown_name,
                "expression" => &mut self.expression,
                "phrase" => &mut self.phrase,
                "mid_conjunction" => &mut self.mid_conjunction,
                "clause_open" => &mut self.clause_open,
                "particle_particle" => &mut self.particle_particle,
                "after_interjection" => &mut self.after_interjection,
                "noun_noun" => &mut self.noun_noun,
                "stray_affix" => &mut self.stray_affix,
                "kana_mismatch" => &mut self.kana_mismatch,
                "particle_head" => &mut self.particle_head,
                "function_freq_percent" => &mut self.function_freq_percent,
                "extra_form" => &mut self.extra_form,
                "conjugated_kana" => &mut self.conjugated_kana,
                "shadowed_potential" => &mut self.shadowed_potential,
                "mid_imperative" => &mut self.mid_imperative,
                other => return Err(format!("no cost named {other}")),
            };
            *slot = v;
        }
        Ok(self)
    }

    /// The cost of reading `node` after `prev` (a state).
    pub(super) fn connection(&self, prev: usize, node: &Node) -> i32 {
        use Class as C;
        let prev = CLASSES.get(prev).copied();
        let head = if (node.particle_head
            && matches!(prev, Some(C::Noun | C::Suffix | C::Unknown | C::Particle)))
            || (node.kana_head && matches!(prev, Some(C::NaAdjective | C::Noun)))
        {
            self.particle_head
        } else {
            0
        };
        head + match (prev, node.class) {
            (None, C::Particle | C::Suffix | C::Auxiliary) => self.clause_open,
            (Some(_), C::Conjunction | C::Interjection) => self.mid_conjunction,
            // A particle takes の freely: などの, からの, での.
            (Some(C::Particle), C::Particle) if node.base == "の" => 0,
            (Some(C::Particle), C::Particle) => self.particle_particle,
            (Some(C::Interjection), _) => self.after_interjection,
            (Some(C::Prefix), C::Noun | C::Suffix | C::NaAdjective) => 0,
            (Some(C::Prefix), _) => self.stray_affix,
            (Some(C::Noun | C::Unknown), C::Suffix) => 0,
            (_, C::Suffix) => self.stray_affix,
            (Some(C::Noun), C::Noun) => self.noun_noun,
            (Some(C::Noun), _) if node.kanji_expression => self.noun_noun,
            _ => 0,
        }
    }

    /// The frequency tags of the form of `e` written as `form`.
    pub(super) fn freq(&self, e: &ArchivedWordEntry, form: &str) -> i32 {
        let tags = e
            .kanji_forms
            .iter()
            .find(|k| k.text.as_str() == form)
            .map(|k| &k.priorities)
            .or_else(|| {
                e.reading_forms
                    .iter()
                    .find(|r| r.text.as_str() == form)
                    .map(|r| &r.priorities)
            });
        let Some(tags) = tags.filter(|t| !t.is_empty()) else {
            return self.no_freq;
        };
        // news1, ichi1, spec1/2, gai1: the commonest words.
        if tags.iter().any(|f| {
            !matches!(f.kind, ArchivedFreqKind::Nf)
                && (f.value == 1 || matches!(f.kind, ArchivedFreqKind::Spec))
        }) {
            return 0;
        }
        // nf01 (the 500 commonest) … nf48: graded up to `some_freq`.
        let nf = tags
            .iter()
            .filter(|f| matches!(f.kind, ArchivedFreqKind::Nf))
            .map(|f| i32::from(f.value))
            .min();
        match nf {
            Some(nf) => self.some_freq * nf / 48,
            None => self.some_freq,
        }
    }
}
