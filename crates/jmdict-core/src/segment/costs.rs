//! What each trait of a reading costs.

use jmdict_types::{ArchivedFreqKind, ArchivedWordEntry};

use super::*;

/// Declares [`Costs`]: each cost once, with its doc and default.
macro_rules! costs {
    ($($(#[$doc:meta])* $name:ident: $default:expr,)*) => {
        /// What each trait of a reading costs; lower is likelier. Every word pays
        /// `word`, so fewer, longer words win unless they are rarer. Tuned against
        /// the corpus by `tests/segmentation.rs` (`SEG_COSTS` overrides them).
        #[derive(Debug, Clone)]
        pub struct Costs {
            $($(#[$doc])* pub $name: i32,)*
        }

        impl Default for Costs {
            fn default() -> Self {
                Self { $($name: $default,)* }
            }
        }

        impl Costs {
            /// The cost named `name`, for [`Costs::with`].
            fn named(&mut self, name: &str) -> Option<&mut i32> {
                match name {
                    $(stringify!($name) => Some(&mut self.$name),)*
                    _ => None,
                }
            }
        }
    };
}

costs! {
    /// What every word pays: fewer, longer words are likelier.
    word: 1000,
    /// Per sense before the one a class comes from: 歯 (noun) is は's later
    /// reading, after the particle.
    later_sense: 100,
    /// The form read has a frequency tag, but not a top one: news2, ichi2,
    /// gai2, or the rarest nf band (nf48; nf01 costs a 48th of it).
    some_freq: 500,
    /// The form read has no frequency tag.
    no_freq: 1200,
    /// Kana text read as a word usually written in kanji: は as 歯.
    kana_for_kanji: 1000,
    /// A lone kana that isn't a particle, auxiliary or affix.
    lone_kana: 1500,
    /// One char no word covers.
    unknown_char: 4000,
    /// A katakana run no word covers, read as one name or loanword.
    unknown_katakana: 2500,
    /// Kanji no word covers before an honorific, read as one name (田中さん).
    unknown_name: 1500,
    /// An expression (それは, という): a breakdown would rather show its
    /// words, and the grammar layer names the pattern.
    expression: 0,
    /// An expression of kanji and particles, a phrase its words make up
    /// (と言う, 雨が降る): one word in JMdict, words to a learner.
    phrase: 700,
    /// A conjunction or interjection inside a clause: では after a noun is
    /// で|は.
    mid_conjunction: 600,
    /// A clause opening on a particle, auxiliary or suffix.
    clause_open: 800,
    /// A particle right after another, but の (などの, からの).
    particle_particle: 100,
    /// A word right after an interjection, with no punctuation between:
    /// 今日は家で is 今日|は, not the greeting.
    after_interjection: 1200,
    /// Two nouns side by side: often one compound read in two.
    noun_noun: 300,
    /// An affix not where it attaches: a suffix after anything but a noun,
    /// a prefix before anything but a noun.
    stray_affix: 700,
    /// Text that is none of the entry's spellings, found only because the
    /// index folds kana: があ for ガー.
    kana_mismatch: 1500,
    /// A kana content word without a top frequency tag opening on a
    /// particle's kana right after a noun or particle: は|どう read as
    /// 波動, は|めった, が|あ. (とても, もう are common: no cost.)
    particle_head: 1000,
    /// The share, in percent, of the frequency cost one-kana particles and
    /// auxiliaries pay: JMdict tags few of them (ん, ぬ), common as they
    /// are.
    function_freq_percent: 50,
    /// A verb form only the lattice reads (the bare ます-stem, ん, ねば):
    /// where a noun is written the same (休み), the noun is likelier.
    extra_form: 600,
    /// An imperative that doesn't end its sentence (see [`mid_imperative`]).
    mid_imperative: 500,
    /// A conjugated form spelled in kana of a verb written in kanji: it
    /// ties with a plain kana word of the same span, which is likelier
    /// (さっそう is 颯爽, not 察す's volitional).
    conjugated_kana: 100,
    /// A verb's potential where another verb is spelled the same in a form
    /// of its own: 切り抜けた is 切り抜ける's past more than 切り抜く's
    /// potential.
    shadowed_potential: 100,
    /// An い adjective's stem before すぎる or そう (難し|すぎる), read only
    /// there: likelier than a noun spelled the same (難|しすぎる, 高|すぎる).
    adjective_stem: -100,
    /// A word whose every sense is archaic (で候 for で|そう).
    archaic: 1000,
    /// A noun JMdict lists as a kanji word and a katakana one
    /// (新型インフルエンザ): more than the two words and their join.
    mixed_compound: 1500,
    /// The particle し right after a noun or particle, or なり right after
    /// a particle.
    shi_after_noun: 1500,
    /// みたい "like" right after a て or で (して|みたい is みる + たい).
    mitai_after_te: 500,
    /// A kana noun usually written in kanji where the text is a plain verb
    /// or adjective too (よい: 宵 or 良い).
    kana_noun: 200,
    /// A kana ん negative ending in さん, likelier a name and さん.
    san_negative: 800,
}

impl Costs {
    /// `self` with the `name=value` pairs of `spec` (comma-separated) set.
    pub fn with(mut self, spec: &str) -> Result<Self, String> {
        for pair in spec.split(',').filter(|p| !p.trim().is_empty()) {
            let (k, v) = pair
                .split_once('=')
                .ok_or_else(|| format!("not name=value: {pair}"))?;
            let v: i32 = v.trim().parse().map_err(|e| format!("{pair}: {e}"))?;
            *self
                .named(k.trim())
                .ok_or_else(|| format!("no cost named {}", k.trim()))? = v;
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
            // に after 来週 (read as an adverb) or 休み (as 休む's stem).
            || (node.kana_head
                && node.base.starts_with('に')
                && matches!(prev, Some(C::Adverb | C::Verb)))
        {
            self.particle_head
        } else {
            0
        };
        head + match (prev, node.class) {
            (None, C::Particle | C::Suffix | C::Auxiliary) => self.clause_open,
            (Some(_), C::Conjunction | C::Interjection) => self.mid_conjunction,
            // The particle し follows a predicate (高いし): after a noun or
            // particle, し is する's (検討|し始めた, であると|し).
            (Some(C::Noun | C::Suffix | C::Particle), C::Particle) if node.base == "し" => {
                self.shi_after_noun
            }
            // The particle なり follows a noun or verb (見るなり): after と
            // or に, なり is なる's (秋晴れと|なり).
            (Some(C::Particle), C::Particle) if node.base == "なり" => self.shi_after_noun,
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

/// Whether `e` is in the everyday vocabulary list (`ichi1`), not only
/// common in newspapers.
pub(super) fn everyday(e: &ArchivedWordEntry) -> bool {
    e.kanji_forms
        .iter()
        .flat_map(|k| k.priorities.iter())
        .chain(e.reading_forms.iter().flat_map(|r| r.priorities.iter()))
        .any(|f| matches!(f.kind, ArchivedFreqKind::Ichi) && f.value == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spec_sets_costs_by_name() {
        let costs = Costs::default()
            .with("word=5, shadowed_potential = 7,")
            .unwrap();
        assert_eq!((costs.word, costs.shadowed_potential), (5, 7));
        assert_eq!(costs.phrase, Costs::default().phrase);
        assert!(Costs::default().with("").is_ok());
    }

    #[test]
    fn a_bad_spec_says_why() {
        let err = |spec: &str| Costs::default().with(spec).unwrap_err();
        assert_eq!(err("nope=1"), "no cost named nope");
        assert_eq!(err("word"), "not name=value: word");
        assert!(err("word=x").starts_with("word=x: "));
    }

    #[test]
    fn a_form_with_no_frequency_tag_pays_no_freq() {
        let costs = Costs::default();
        assert_eq!(costs.freq(test_entry("本"), "本"), costs.no_freq);
    }

    #[test]
    fn connections_cost_by_the_classes_met() {
        let costs = Costs::default();
        let node = |class: Class| Node {
            class,
            ..unknown(&['本'], 1, 0)
        };
        assert_eq!(
            costs.connection(START, &node(Class::Particle)),
            costs.clause_open
        );
        let noun = state(Class::Noun);
        assert_eq!(costs.connection(noun, &node(Class::Noun)), costs.noun_noun);
        assert_eq!(costs.connection(noun, &node(Class::Suffix)), 0);
        assert_eq!(
            costs.connection(state(Class::Verb), &node(Class::Suffix)),
            costs.stray_affix
        );
        // The particle し follows a predicate, not a noun (検討|し始めた).
        let shi = Node {
            base: "し".into(),
            ..node(Class::Particle)
        };
        assert_eq!(costs.connection(noun, &shi), costs.shi_after_noun);
        assert_eq!(
            costs.connection(state(Class::Particle), &shi),
            costs.shi_after_noun
        );
        let nari = Node {
            base: "なり".into(),
            ..node(Class::Particle)
        };
        assert_eq!(
            costs.connection(state(Class::Particle), &nari),
            costs.shi_after_noun
        );
        assert_eq!(costs.connection(noun, &nari), 0);
        assert_eq!(costs.connection(state(Class::Adjective), &shi), 0);
    }

    #[test]
    fn a_kana_head_pays_after_the_classes_its_particle_follows() {
        let costs = Costs::default();
        // A kana verb opening on a particle's kana: になう for になった.
        let head = |base: &str| Node {
            class: Class::Verb,
            base: base.into(),
            kana_head: true,
            ..unknown(&['に'], 1, 0)
        };
        let pays = |prev, base| costs.connection(state(prev), &head(base)) == costs.particle_head;
        assert!(pays(Class::Noun, "かける"));
        // 来週 read as an adverb, 休み as 休む's stem: only に is a particle.
        assert!(pays(Class::Adverb, "になう") && pays(Class::Verb, "になう"));
        assert!(!pays(Class::Adverb, "もつ") && !pays(Class::Verb, "とく"));
    }
}
