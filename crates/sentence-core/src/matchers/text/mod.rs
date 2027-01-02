//! Text patterns, as written or conjugated, on word edges.

mod keep;
mod misspelled;
mod plain;

use crate::matchers::has_object;
use crate::*;
use std::cell::RefCell;

/// できる in kana and kanji.
const DEKIRU: [&str; 2] = ["できる", "出来る"];

/// The points shown inside a longer point that ends with them (see
/// [`drop_nested`]): ます, ている, ていた, ていく, てくる, たい, ば, たら, なさい
/// and the particles の, に, は, か.
const NESTED_SHOWN: &[PointId] = &[
    PointId::Masu,
    PointId::Nasai,
    PointId::TeIru,
    PointId::TeIta,
    PointId::TeIku,
    PointId::TeKuru,
    PointId::Tai,
    PointId::Ba,
    PointId::Tara,
    PointId::NoParticle,
    PointId::NiParticle,
    PointId::WaParticle,
    PointId::KaParticle,
    PointId::QuestionKa,
];

/// A position text patterns are tried from, and what the words around it
/// say about the points that may start there.
struct PatternStart<'a> {
    text: &'a Text<'a>,
    pos: usize,
    /// What a point starting here comes after.
    head: Head<'a>,
    /// Not where a pattern may start: inside a word.
    soft_start: bool,
    /// Inside a word, but not at a compound's edge: only a suffix point
    /// ending the word (新|型, 痛|み).
    inside: bool,
    /// The て, で, た or だ after a verb's sound change (持っ|て).
    own_ending: bool,
    /// In an adjective, an edge between a kanji and its kana (温|かい):
    /// only a point after an adjective's stem or a suffix goes there
    /// (寒|がる), not かい.
    okurigana: bool,
    /// The end of the plain verb whose last kana is here (食べ|る), where a
    /// point holding it starts (るところだ, ることがある).
    tail_end: Option<usize>,
    /// The word starting here, for a prefix point ending inside it.
    word_here: Option<&'a Word>,
    /// The longest length whose point was turned down only for what it
    /// comes after: a shorter match there would be a piece of it (の of
    /// よいのか once のか is out).
    refused: Cell<usize>,
    /// Whether the word starting here, cut at an end, leaves a rest no
    /// likely word reads: worked out once per end.
    unread_rest: RefCell<Vec<(usize, bool)>>,
}

/// Whether `p` is a conjugated verb's sound change (持っ|て, 選ん|だ,
/// 泳い|だ): its っ, ん or い opens no point (not って "they say", not
/// んだ), and its て, で, た or だ alone is the form's ending (not the
/// copula だ), read only as the て-form point.
fn sound_change(text: &Text<'_>, p: usize) -> bool {
    let ending = |c: &char| ['て', 'で', 'た', 'だ'].contains(c);
    text.chars
        .get(p)
        .is_some_and(|c| ['っ', 'ん', 'い'].contains(c))
        && text.chars.get(p + 1).is_some_and(ending)
        && text.word_at(p).is_some_and(|w| {
            w.start < p
                && p + 1 < w.end()
                && ((matches!(w.class, Class::Verb | Class::Auxiliary) && !w.reasons.is_empty())
                    // An expression in its own past (だった).
                    || (w.class == Class::Expression
                        && text.chars.get(w.end() - 1).is_some_and(ending)))
        })
}

/// The end of the plain verb whose last kana is at `start` (食べ|る).
fn verb_tail_end(text: &Text<'_>, start: usize) -> Option<usize> {
    let w = text.word_at(start).filter(|w| {
        w.start < start && start + 1 == w.end() && w.class == Class::Verb && w.reasons.is_empty()
    })?;
    let u_row = text.chars.get(start).is_some_and(|&c| {
        matches!(
            c,
            'う' | 'く' | 'ぐ' | 'す' | 'つ' | 'ぬ' | 'ぶ' | 'む' | 'る'
        )
    });
    u_row.then_some(w.end())
}

impl<'a> PatternStart<'a> {
    fn new(text: &'a Text<'a>, start: usize) -> Self {
        let soft_start = !text.can_start(start);
        let okurigana = soft_start
            && text
                .word_around(start)
                .is_some_and(|w| w.class == Class::Adjective)
            && text.soft_start(start)
            && start > 0
            && text
                .chars
                .get(start - 1)
                .is_some_and(|&c| japanese_utils::is_kanji(c))
            && text
                .chars
                .get(start)
                .is_some_and(|&c| japanese_utils::is_kana(c));
        Self {
            text,
            pos: start,
            head: head_before(text, start),
            soft_start,
            inside: soft_start && !text.soft_start(start),
            own_ending: start > 0 && sound_change(text, start - 1),
            okurigana,
            tail_end: verb_tail_end(text, start),
            word_here: text.word_starting(start).filter(|w| w.len >= 2),
            refused: Cell::new(0),
            unread_rest: RefCell::default(),
        }
    }

    /// Whether a pattern of `len` chars ends where it may. Inside a
    /// compound (泳ぎ|方, 乗り|込んだ) a pattern may start or end, but not
    /// both: it is the compound's head or its tail. One char inside a word
    /// is a kana of its ending or of a compound (な of 買わなかった), not a
    /// particle, unless it ends the word (ば of 急げば).
    fn ends_well(&self, len: usize) -> bool {
        let (text, start) = (self.text, self.pos);
        (len >= 2 || text.word_start(start) || text.word_end(start + len))
            && (text.can_end(start, start + len)
                || (!self.soft_start && text.soft_end(start, start + len)))
    }

    /// Whether a prefix point of `len` chars ends inside the word that
    /// starts here (各|国, 真っ|暗): the rest is a word, or an adjective's
    /// stem.
    fn prefix_end(&self, len: usize) -> bool {
        self.word_here.is_some_and(|w| {
            len < w.len && {
                let rest = self.text.slice(self.pos + len, w.end()).unwrap_or_default();
                !jmdict_core::lookup(rest).is_empty()
                    || jmdict_core::lookup(&format!("{rest}い"))
                        .iter()
                        .any(|e| segment::classes(e).contains(Class::Adjective))
            }
        })
    }

    /// Whether a pattern of `len` chars from a verb's last kana goes past
    /// the verb, three chars or more (not うと of 言うと, るな).
    fn past_verb_tail(&self, len: usize) -> bool {
        self.tail_end
            .is_some_and(|end| len >= 3 && self.pos + len > end)
            && self.text.can_end(self.pos, self.pos + len)
    }

    /// Whether a pattern of `len` chars may be here at all.
    fn fits_text(&self, len: usize) -> bool {
        if self.inside {
            self.text.word_end(self.pos + len) || self.past_verb_tail(len)
        } else {
            self.ends_well(len) || self.prefix_end(len)
        }
    }

    /// Whether `e`, `len` chars long, may be here as an affix or not.
    fn affix(&self, e: &GrammarEntry, len: usize) -> bool {
        if self.inside {
            (e.suffix && !e.after.is_empty() && self.text.word_end(self.pos + len))
                || self.past_verb_tail(len)
        } else {
            self.ends_well(len) || (e.prefix && self.prefix_end(len))
        }
    }

    /// Whether `w`, cut at `end`, leaves a rest no likely word reads.
    fn rest_unread(&self, w: &Word, end: usize) -> bool {
        if let Some(&(_, unread)) = self.unread_rest.borrow().iter().find(|(e, _)| *e == end) {
            return unread;
        }
        let rest = self.text.slice(end, w.end()).unwrap_or_default();
        let n = rest.chars().count();
        let unread = !segment::candidates_at(rest, 0, &segment::Costs::default())
            .iter()
            // A likely one: not わなかった as 悪い's.
            .any(|c| c.len == n && c.class != Class::Unknown && c.cost <= 2000);
        self.unread_rest.borrow_mut().push((end, unread));
        unread
    }

    /// Whether a match of `len` chars a point turned down for what it comes
    /// after doesn't hide is a whole word: に of 日本に行きます once に行く
    /// is out (a point that names no `after` of its own).
    fn whole_word(&self, entries: &[Arc<GrammarEntry>], len: usize) -> bool {
        let (text, start) = (self.text, self.pos);
        entries.iter().all(|e| e.after.is_empty())
            && text.word_at(start).is_some_and(|w| {
                (w.start == start
                    && (w.len == len
                        // Or up to a point's edge inside it: the に of には.
                        || (len < w.len && text.edge(start + len))))
                    // Or from one to its end: the か of ですか.
                    || (w.start < start
                        && start + len == w.end()
                        && text.can_start(start))
            })
    }
}

impl Analyzer<'_> {
    /// The longest text pattern at each point that ends where it may,
    /// less those inside a longer one.
    pub(crate) fn text_matches(&self, text: &Text<'_>) -> Vec<GrammarMatch> {
        let mut found = Vec::new();
        for start in 0..text.len() {
            if sound_change(text, start) {
                continue;
            }
            let Some(rest) = text.from(start) else {
                continue;
            };
            let pattern_start = PatternStart::new(text, start);
            if let Some(m) = self.text_match_from(&pattern_start, rest) {
                found.push(m);
            }
        }
        drop_nested(found, text)
    }

    /// The longest text pattern from `start` that ends where it may.
    fn text_match_from(&self, start: &PatternStart<'_>, rest: &str) -> Option<GrammarMatch> {
        let (mut entries, len) = self
            .dict
            .matches_at_where(rest, MAX_PATTERN_CHARS, |e, len| start.keep(e, len))
            .into_iter()
            .find(|&(_, len)| start.fits_text(len))
            .filter(|(entries, len)| {
                *len >= start.refused.get() || start.whole_word(entries, *len)
            })?;
        // A homograph comes along in its partner's group: だから is
        // kara-reason's spelling, not kara-from's.
        if let Some(matched) = start.text.slice(start.pos, start.pos + len)
            && entries.iter().any(|e| e.keys().any(|k| k == matched))
        {
            entries.retain(|e| e.keys().any(|k| k == matched));
        }
        Some(GrammarMatch::new(start.pos, len, entries, MatchKind::Text))
    }
}

/// `found` less the matches a longer one holds. てもいい holds the
/// particle も; only the pattern is worth showing. But ます, ている, たい
/// and the particles の, に, は, か ending a point its own pattern doesn't
/// spell are shown too: the ます of ています (a form of ている), the たい of
/// てみたい, the てる of くなってる, the か of ですか; not the に of による.
/// A は, に or の a listed form spells (の割には, ことは) stays in it; か
/// shows unless the pattern itself spells it: ですか is a form of です,
/// but its か is a question. ます always shows: the polite ending of
/// ませんか, くれませんか is worth seeing. So does たら, which てみたら
/// lists. Only a point that is itself
/// shown hides a longer one: みたい inside てみたい doesn't hide the たい.
/// Any point hides a particle (ずに, itself inside a point, still holds
/// its に).
fn drop_nested(found: Vec<GrammarMatch>, text: &Text<'_>) -> Vec<GrammarMatch> {
    let within = |m: &GrammarMatch, o: &GrammarMatch| {
        (o.start, o.len) != (m.start, m.len) && o.start <= m.start && m.end() <= o.end()
    };
    let top: Vec<bool> = found
        .iter()
        .map(|m| !found.iter().any(|o| within(m, o)))
        .collect();
    // Nor a point inside the same point (れば inside ければ).
    let in_same = |m: &GrammarMatch| found.iter().any(|o| within(m, o) && m.shares_point(o));
    let hidden = |m: &GrammarMatch| {
        let shown = m.entries.iter().any(|e| NESTED_SHOWN.contains(&e.id));
        let pattern_only = m.entries.iter().any(|e| {
            [
                PointId::Masu,
                PointId::Tara,
                PointId::KaParticle,
                PointId::QuestionKa,
            ]
            .contains(&e.id)
        });
        let inner = text.slice(m.start, m.end()).unwrap_or_default();
        let end = m.end();
        // ます of a polite word, not of ますます.
        let masu = m.has(PointId::Masu)
            && text
                .word_at(m.start)
                .is_some_and(|w| end <= w.end() && w.reasons.contains(Reason::Polite));
        found.iter().zip(&top).any(|(o, &top)| {
            let spelled = !masu
                && o.entries.iter().any(|e| {
                    e.pattern.contains(inner)
                        || (!pattern_only && e.keys().any(|k| k.contains(inner)))
                });
            // Ending it, or but for a question か (いただけますか).
            let ends = end == o.end() || (end + 1 == o.end() && text.chars.get(end) == Some(&'か'));
            (o.start, o.len) != (m.start, m.len)
                && (top || m.len == 1)
                && o.start <= m.start
                && end <= o.end()
                && !(shown && ends && !spelled)
        })
    };
    let keep: Vec<bool> = found.iter().map(|m| !in_same(m) && !hidden(m)).collect();
    found
        .into_iter()
        .zip(keep)
        .filter_map(|(m, k)| k.then_some(m))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of<'s>(sentence: &'s str, words: &'s [Word]) -> Text<'s> {
        Text::new(sentence, words)
    }

    #[test]
    fn a_sound_change_is_the_kana_before_the_verbs_ending() {
        let s = "本を泳いだ";
        let words = crate::tests::dict_words(s);
        let text = text_of(s, &words);
        assert!(sound_change(&text, 3));
        assert!(!sound_change(&text, 2) && !sound_change(&text, 4));
    }

    #[test]
    fn a_plain_verbs_last_kana_ends_it() {
        let s = "食べる時";
        let words = crate::tests::dict_words(s);
        let text = text_of(s, &words);
        assert_eq!(verb_tail_end(&text, 2), Some(3));
        assert_eq!(verb_tail_end(&text, 1), None);
        assert_eq!(verb_tail_end(&text, 3), None);
    }

    #[test]
    fn a_match_inside_a_longer_one_is_dropped_unless_shown() {
        let s = "もうのも";
        let words = crate::tests::dict_words(s);
        let text = text_of(s, &words);
        let point = |id| crate::tests::dict().by_id(id).unwrap();
        let m = |start, len, ids: &[PointId]| {
            GrammarMatch::new(
                start,
                len,
                ids.iter().map(|&i| point(i)).collect(),
                MatchKind::Text,
            )
        };
        let spans = |found: Vec<GrammarMatch>| -> Vec<(usize, usize)> {
            found.iter().map(|m| (m.start, m.len)).collect()
        };
        // The same point inside itself, and a particle inside a point.
        let found = vec![
            m(0, 3, &[PointId::Mou]),
            m(1, 2, &[PointId::Mou]),
            m(1, 1, &[PointId::MoParticle]),
        ];
        assert_eq!(spans(drop_nested(found, &text)), [(0, 3)]);
        // の ending a point its pattern doesn't spell shows.
        let found = vec![m(0, 3, &[PointId::Mou]), m(2, 1, &[PointId::NoParticle])];
        assert_eq!(spans(drop_nested(found, &text)), [(0, 3), (2, 1)]);
        // Apart, both stay.
        let found = vec![m(0, 2, &[PointId::Mou]), m(3, 1, &[PointId::MoParticle])];
        assert_eq!(spans(drop_nested(found, &text)), [(0, 2), (3, 1)]);
    }
}
