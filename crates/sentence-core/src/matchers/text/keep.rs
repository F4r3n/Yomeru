//! Whether a point the grammar dictionary spells at a position is read
//! there: each rule a check of its own.

use super::*;

/// Whether no entry spelled `k` conjugates, one at least: つく isn't the
/// adverb つい's.
fn fixed_word(k: &str) -> bool {
    let fixed = |x: &&segment::Entry| {
        !segment::classes(x).iter().any(|c| {
            matches!(
                c,
                Class::Verb | Class::Adjective | Class::Auxiliary | Class::Expression
            )
        })
    };
    let entries = jmdict_core::lookup(k);
    let mut spelled = entries.iter().filter(|x| spelled(x, k));
    spelled.next().is_some_and(fixed) && spelled.all(fixed)
}

/// A content word, not an expression holding particles (には, これにより,
/// そのような).
fn content(w: &Word) -> bool {
    w.entry.is_some()
        && matches!(
            w.class,
            Class::Noun | Class::NaAdjective | Class::Verb | Class::Adjective | Class::Adverb
        )
}

/// Whether `t` is a word, conjugated or a verb's stem (書き|方, 太り|気味,
/// 驚いた|ことに) too; not one cut at っ (けっ|こう, though けっ is an
/// interjection).
fn is_word(t: &str) -> bool {
    let n = t.chars().count();
    n > 0
        && !t.ends_with('っ')
        && (jmdict_core::lookup_longest_match(t, n).is_some_and(|(_, l)| l == n)
            || !segment::masu_stem_verbs(t).is_empty())
}

/// Whether `t` is a verb's form: its stem, or a conjugation (あった, やり).
fn verb_form(t: &str) -> bool {
    t == "し"
        || !segment::masu_stem_verbs(t).is_empty()
        || deinflect::deinflect(t).iter().any(|f| {
            f.text != t
                && jmdict_core::lookup(&f.text)
                    .iter()
                    .any(|e| segment::classes(e).contains(Class::Verb))
        })
}

impl PatternStart<'_> {
    /// Whether `e`, `len` chars from here, is read here.
    pub(super) fn keep(&self, e: &GrammarEntry, len: usize) -> bool {
        let end = self.pos + len;
        let matched = self.text.slice(self.pos, end).unwrap_or_default();
        if self.after_number(e, len)
            || self.compound_head(e, end)
            || self.not_its_ending(e, end, matched)
            || self.not_said_inside(e)
            || self.in_own_stem(e, end)
            // An adjective's own suffix (熱っぽい, 未練がましい) goes there too.
            || (self.okurigana && !e.suffix && !e.after.contains(&After::AdjectiveStem))
            || self.conjugated_misread(e, end, matched)
            || self.cuts_conjugated_word(e, end)
            || self.before_own_masu(end)
            || (self.own_ending && len == 1 && e.pattern != "て")
            || self.copula_on_verb(e, matched)
            || self.copula_in_deru(e, matched)
            || self.negative_stem(e, end)
            || self.even_if(e, end)
            || self.across_words(e, end)
            || !self.affix(e, len)
        {
            return false;
        }
        let fits = self.ends_right(e, end, matched)
            && !self.before_suru(e, end)
            && !self.quote_mismatch(e, end)
            && !self.before_particle(e, end)
            && !self.kanji_inside_word(e, matched)
            && !self.misspelled(e, matched);
        // A point that names what it comes after isn't found elsewhere:
        // then the text's other forms of that length are tried (いないとして
        // is とする's, not として "as").
        if fits && !fits_after(e, &self.head, matched) {
            if self.fits_text(len) {
                self.refused.set(self.refused.get().max(len));
            }
            return false;
        }
        fits
    }

    /// One kanji right after a number is its counter (時 of ８時, not
    /// toki), unless the point goes after an amount (its `after`, or a
    /// formation "Number + 代").
    fn after_number(&self, e: &GrammarEntry, len: usize) -> bool {
        let (chars, start) = (&self.text.chars, self.pos);
        len == 1
            && start > 0
            && chars
                .get(start)
                .is_some_and(|&c| japanese_utils::is_kanji(c))
            && chars
                .get(start - 1)
                .is_some_and(|&c| japanese_utils::is_numeral(c))
            && !e.after.contains(&After::Amount)
            && !e.formation.iter().any(|f| f.starts_with("Number"))
    }

    /// A compound verb's first half, a verb's ます-stem, is that verb, not
    /// a point spelled the same (通り of 通り抜けた, 通り過ぎた isn't "as"),
    /// but for a prefix point.
    fn compound_head(&self, e: &GrammarEntry, end: usize) -> bool {
        let (text, start) = (self.text, self.pos);
        !e.prefix
            && text.soft(end)
            && text.word_at(start).is_some_and(|w| {
                w.start == start && end < w.end() && w.class == Class::Verb && w.entry.is_some()
            })
            && !segment::masu_stem_verbs(text.slice(start, end).unwrap_or_default()).is_empty()
    }

    /// A compound's second half, conjugated, is the compound's own ending:
    /// the point is there only if the word the dictionary lists whole ends
    /// in it (走り抜く ends in 抜く; 通り抜ける ends in 抜ける, not 抜く's
    /// potential).
    fn not_its_ending(&self, e: &GrammarEntry, end: usize, matched: &str) -> bool {
        let (text, start) = (self.text, self.pos);
        !e.keys().any(|k| k == matched)
            && text.word_at(start).is_some_and(|w| {
                w.entry.is_some()
                    && w.start < start
                    && start < w.start + w.stem
                    && end <= w.end()
                    && !e.keys().any(|k| w.base.ends_with(k))
                    // After a ます-stem: a compound verb (not 取っ of
                    // 取ってくれた, read as 取って来る's).
                    && !segment::masu_stem_verbs(text.slice(w.start, start).unwrap_or_default())
                        .is_empty()
            })
    }

    /// Inside a word the dictionary lists whole, a point with
    /// `inside_glosses` only where the word's first sense says it
    /// (食べかける "to start eating", not 出かける "to go out", whose later
    /// "to be about to leave" is rare).
    fn not_said_inside(&self, e: &GrammarEntry) -> bool {
        let start = self.pos;
        self.text
            .word_around(start)
            .and_then(|w| w.entry)
            .is_some_and(|entry| !said_inside(e, entry))
    }

    /// Nor, without `inside_glosses` or an affix flag, a point that takes
    /// chars of a word's own stem, the part its dictionary form shares:
    /// らしい of すばらしい, たり of ぴったり, 込む of 見込まれる, あり of
    /// あり金, 通り of 通り過ぎた, 立て of 立てさせる. Its conjugated ending
    /// (燃え|ている) is open.
    fn in_own_stem(&self, e: &GrammarEntry, end: usize) -> bool {
        e.inside_glosses.is_empty()
            && !e.suffix
            && !e.prefix
            && (self.in_stem() || self.in_kana_word(end))
    }

    /// A verb's a-row stem read alone as its negative (行か|へん), no
    /// ending of its own after the stem.
    fn bare_negative_stem(&self, w: &Word) -> bool {
        w.reasons == Reasons::of(&[Reason::Negative])
            && self
                .text
                .word(w)
                .chars()
                .next_back()
                .is_some_and(|c| "わかがさたなばまら".contains(c))
    }

    /// Where `w`'s stem, the part its dictionary form shares, ends.
    fn stem_end(&self, w: &Word) -> usize {
        w.start
            + self
                .text
                .word(w)
                .chars()
                .zip(w.base.chars())
                .take_while(|(a, b)| a == b)
                .count()
    }

    /// Whether here is inside a content word's stem, after a head no word
    /// reads (すばら, ぴっ), unlike 私|たち, 子供|らしい. A verb's only when
    /// it is a bare negative stem: から of 分から|へん.
    fn in_stem(&self) -> bool {
        let (text, start) = (self.text, self.pos);
        text.word_at(start).is_some_and(|w| {
            let bare = self.bare_negative_stem(w);
            content(w)
                && (w.class != Class::Verb || bare)
                && w.start < start
                && start < self.stem_end(w)
                && (bare || !is_word(text.slice(w.start, start).unwrap_or_default()))
        })
    }

    /// An adverb or adjective written in kana only hides no point in its
    /// stem, whatever its later chars spell (うっ|すら, あ|えて, なん|とか),
    /// unless what comes before is a demonstrative (その|ような), a verb's
    /// form (あった|ら, やり|かねない) or ends in の (いつもの|ように).
    fn in_kana_word(&self, end: usize) -> bool {
        let (text, start) = (self.text, self.pos);
        text.word_at(start).is_some_and(|w| {
            let before = text.slice(w.start, start).unwrap_or_default();
            w.entry.is_some()
                && matches!(w.class, Class::Adverb | Class::Adjective)
                && w.start < start
                && end <= self.stem_end(w)
                && text
                    .word(w)
                    .chars()
                    .all(kana_letter)
                && !before.ends_with('の')
                && text.chars.get(start) != Some(&'の')
                && !(before.chars().count() == 2
                    && ["こ", "そ", "あ", "ど"].iter().any(|d| before.starts_with(d)))
                // どうし|たら: any end of it.
                && !before.char_indices().any(|(i, _)| {
                    let t = &before[i..];
                    (t == "し" || t.chars().count() > 1) && verb_form(t)
                })
        })
    }

    /// A point read conjugated is neither a word's form that doesn't
    /// conjugate ([`fixed_word`]) nor a run of particles: なよ, split な|よ,
    /// isn't なる's.
    fn conjugated_misread(&self, e: &GrammarEntry, end: usize, matched: &str) -> bool {
        let start = self.pos;
        // The words under the point are all particles, one at least.
        let particles_only = || {
            let particle = |w: &Word| w.class == Class::Particle && w.reasons.is_empty();
            let mut over = self.text.words_over(start, end).iter();
            over.next().is_some_and(particle) && over.all(particle)
        };
        !e.keys().any(|k| k == matched) && (e.keys().all(fixed_word) || particles_only())
    }

    /// The だ of 学んだ is the past's, not the copula: a point starts on it
    /// only as the voiced た it also spells (だら of 飲んだら, たら), not
    /// だの of 学んだの, nor だから of 学んだから. Nor is the で of 読んでない
    /// です's: it is ている's.
    fn copula_on_verb(&self, e: &GrammarEntry, matched: &str) -> bool {
        self.own_ending
            && ((matched.starts_with('だ')
                && !e
                    .keys()
                    .any(|k| k.trim_start_matches('〜').starts_with('た')))
                || (matched.starts_with('で') && e.id == PointId::Desu))
    }

    /// The で of 電話にでない is 出る's: no です, で or でなく starts there. In
    /// 幸せでなかった the word is でる too, but not 出る; and right after a
    /// noun (人のためでなく) it's the copula misread, so a particle comes before.
    fn copula_in_deru(&self, e: &GrammarEntry, matched: &str) -> bool {
        let particle = |w: &Word| w.class == Class::Particle;
        [PointId::Desu, PointId::DeParticle, PointId::DeWaNaku].contains(&e.id)
            && matched.starts_with('で')
            && self.text.word_at(self.pos).is_some_and(|w| {
                w.start == self.pos
                    && w.base == "でる"
                    && w.entry.is_some_and(|e| crate::entry::spelled(e, "出る"))
            })
            && self.pos > 0
            && self.text.word_at(self.pos - 1).is_some_and(particle)
    }

    /// The て of ても is "even if", not なくて "not …, and" (しなくても) nor
    /// どうやって "how" (どうやっても "no matter how"); but も may open the
    /// next word (しなくて|もう).
    fn even_if(&self, e: &GrammarEntry, end: usize) -> bool {
        [PointId::Nakute, PointId::DouYatte].contains(&e.id)
            && self.text.chars.get(end) == Some(&'も')
            && self
                .text
                .word_at(end)
                .is_none_or(|w| w.start < end || w.len == 1)
    }

    /// Two words that only spell a point together: the ので of 行くの|では|
    /// 遅い, the たって of 間違ってた|って|言う, the くなって of 行く|な|って
    /// (not of 大きくなる, one word).
    fn across_words(&self, e: &GrammarEntry, end: usize) -> bool {
        let text = self.text;
        match e.id {
            PointId::Node => text
                .word_around(end)
                .is_some_and(|w| text.word(w) == "では"),
            // 参加し|たがっていた: たがる, not したがって "therefore".
            PointId::Shitagatte => text.starts_at(self.pos, "し") && !text.soft(self.pos + 1),
            // 間違ってた|って言う, 食べた|って聞いた: a quote.
            PointId::Tatte => ["言", "思", "聞", "認", "こと"]
                .iter()
                .any(|report| text.starts_at(end, report)),
            PointId::Naru => {
                text.starts_at(self.pos, "く")
                    && text.word_around(self.pos).is_some_and(|w| {
                        w.class == Class::Verb && w.reasons.is_empty() && w.end() == self.pos + 1
                    })
            }
            _ => false,
        }
    }

    /// A godan verb's negative stem before its own ない is no point: やら of
    /// やらなければ.
    fn negative_stem(&self, e: &GrammarEntry, end: usize) -> bool {
        !e.prefix
            && self.text.word_at(self.pos).is_some_and(|w| {
                w.start == self.pos
                    && w.class == Class::Verb
                    && w.reasons.contains(Reason::Negative)
                    && w.stem < w.attach
                    && end == w.start + w.attach
            })
    }

    /// Nor is the start of a conjugated word, stopping inside it (かな of
    /// かなわなかった), but for a prefix point. The rest a word of its own
    /// reads as that word's split (時間さえ|ない, a 冴えない misread).
    fn cuts_conjugated_word(&self, e: &GrammarEntry, end: usize) -> bool {
        let start = self.pos;
        !e.prefix
            && self.text.word_at(start).is_some_and(|w| {
                w.start == start
                    && end < w.end()
                    && !w.reasons.is_empty()
                    && self.rest_unread(w, end)
            })
    }

    /// A verb's stem before its own ます is no point (あり of あります).
    fn before_own_masu(&self, end: usize) -> bool {
        self.text.chars.get(end) == Some(&'ま')
            && self.text.word_at(end).is_some_and(|w| {
                w.start < end && end < w.end() && w.reasons.contains(Reason::Polite)
            })
    }

    /// Whether a point ending at `end` ends as it should: 、 closes a
    /// clause the の ends, but 雨にしろ、 goes on. A sentence's last word is
    /// written as is: といって、 isn't the hearsay という. A dialect point
    /// ends only a sentence: Kansai や, で spell the particles of 市民や、,
    /// 穏やかで、 and 合計で2兆.
    fn ends_right(&self, e: &GrammarEntry, end: usize, matched: &str) -> bool {
        let (text, chars) = (self.text, &self.text.chars);
        let standard = e.variety.is_none();
        let sentence_end = standard
            || chars
                .get(end)
                .is_none_or(|&c| japanese_utils::is_japanese(c) || !c.is_alphanumeric());
        (!e.ends
            || (sentence_end && ends_here(text, end, standard) && e.keys().any(|k| k == matched)))
            && !(e.continues && ends_here(text, end, false))
    }

    /// Whether `e`'s に or と ending at `end` is にする's, になる's or
    /// とする's.
    fn before_suru(&self, e: &GrammarEntry, end: usize) -> bool {
        e.no_suru
            && end > 0
            && self
                .text
                .chars
                .get(end - 1)
                .is_some_and(|c| ['に', 'と'].contains(c))
            && (self
                .text
                .word_starting(end)
                .is_some_and(|w| ["する", "為る", "なる", "成る"].contains(&w.base.as_str()))
                // Or the particle read with it: として (とする).
                || self.text.word_starting(end - 1).is_some_and(|w| {
                    ["にする", "になる", "とする", "となる"].contains(&w.base.as_str())
                }))
    }

    /// A と before a verb of saying or thinking quotes; the と of a quote
    /// is found only there (not 話す: 友達と話す is "with").
    fn quote_mismatch(&self, e: &GrammarEntry, end: usize) -> bool {
        (e.no_quote && quotes_at(self.text, end, true))
            || (e.quote && !quotes_at(self.text, end, false))
    }

    /// A clause-ending point before a particle is the noun it spells:
    /// 試験の結果が出た.
    fn before_particle(&self, e: &GrammarEntry, end: usize) -> bool {
        e.no_particle
            && self.text.word_at(end).is_some_and(|w| {
                w.start == end
                    && w.class == Class::Particle
                    && ["が", "を", "は", "も", "に", "の", "と", "で", "へ", "まで"]
                        .contains(&w.base.as_str())
            })
    }

    /// A one-kanji point that goes after a word (中, 前, 的) isn't the
    /// first kanji of a longer word (中心部), unless the word is an
    /// expression holding it (姿を消す).
    fn kanji_inside_word(&self, e: &GrammarEntry, matched: &str) -> bool {
        let (text, start) = (self.text, self.pos);
        let mut chars = matched.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            return false;
        };
        let prefix = e.prefix
            || e.formation
                .iter()
                .any(|f| e.keys().any(|k| f.starts_with(k)));
        japanese_utils::is_kanji(c)
            && !prefix
            && text.word_start(start)
            && !text.word_end(start + 1)
            && text.word_starting(start).is_some_and(|w| {
                w.entry
                    .is_none_or(|e| !segment::classes(e).contains(Class::Expression))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_helpers_read_the_dictionary() {
        crate::tests::dict();
        // もう doesn't conjugate; 食べる does; nothing is spelled ぬぬ.
        assert!(fixed_word("もう"));
        assert!(!fixed_word("食べる") && !fixed_word("ぬぬ"));
        // A word, or a verb's stem, but not a stem cut at っ.
        assert!(is_word("本") && is_word("食べ") && is_word("泳いだ"));
        assert!(!is_word("") && !is_word("ぴっ"));
        assert!(verb_form("し") && verb_form("食べ") && verb_form("食べた"));
        assert!(!verb_form("本"));
    }
}
