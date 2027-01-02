//! The sentence as the matcher reads it: its chars, its word edges and
//! where a pattern may start or end.

use crate::*;

/// The shortest word part [`soft_edges`] splits off, in chars.
pub(crate) const MIN_COMPOUND_CHARS: usize = 3;

/// Ends a clause: a comma or a sentence's end.
pub(crate) const CLAUSE_END: &str = "、。，．！？!?";

/// Ends a sentence, or the quote it closes.
pub(crate) const SENTENCE_END: &str = "。！？!?」』…";

/// The text of `w` in `chars`.
pub(crate) fn surface(chars: &[char], w: &Word) -> String {
    chars
        .get(w.start..w.end())
        .unwrap_or_default()
        .iter()
        .collect()
}

/// The text from `from` to the clause's end.
pub(crate) fn clause_from(chars: &[char], from: usize) -> String {
    chars
        .iter()
        .skip(from)
        .take_while(|c| !CLAUSE_END.contains(**c))
        .collect()
}

/// Whether a sentence ends at `at`: the text's end or [`SENTENCE_END`].
pub(crate) fn ends_sentence(chars: &[char], at: usize) -> bool {
    chars.get(at).is_none_or(|c| SENTENCE_END.contains(*c))
}

/// How many digits `w` starts with: 2 of １０円.
pub(crate) fn leading_digits(chars: &[char], w: &Word) -> usize {
    chars
        .iter()
        .skip(w.start)
        .take(w.len)
        .take_while(|&&c| japanese_utils::is_digit(c))
        .count()
}

/// A hiragana letter (ぁ to ゖ), not an iteration or voicing mark.
pub(crate) fn kana_letter(c: char) -> bool {
    ('ぁ'..='ゖ').contains(&c)
}

/// [`Text::soft`]: where a word of [`MIN_COMPOUND_CHARS`] or more splits
/// into a dictionary word, as written or conjugated (乗り → 乗る), and text
/// a dictionary word starts. Only within the word's stem, before its
/// conjugated ending.
pub(crate) fn soft_edges(chars: &[char], words: &[Word], n: usize) -> Vec<bool> {
    let mut soft = vec![false; n + 1];
    for w in words
        .iter()
        .filter(|w| w.entry.is_some() && w.len >= MIN_COMPOUND_CHARS)
    {
        // A verb or adjective splits after a verb's ます-stem or an
        // adjective's stem (立ち|上がる, 怖|がる, 古|びた), or a head of two
        // chars (大人|びる), not after any word (異なる isn't 異 + なる).
        let one_piece = matches!(w.class, Class::Verb | Class::Adjective)
            && !w
                .entry
                .is_some_and(|e| segment::classes(e).contains(Class::Expression));
        let Some(text) = chars.get(w.start..w.end()) else {
            continue;
        };
        // 持っ|ていく, 持っ|てくる, listed whole: 持っ alone is no word. Not
        // やってくる "arrive".
        if let Some(rest) = ["持って", "もって"]
            .iter()
            .find_map(|h| w.base.strip_prefix(h))
            && ["いく", "行く", "ゆく", "くる", "来る"].contains(&rest)
            && let Some(te) = soft.get_mut(w.start + 2)
        {
            *te = true;
        }
        // し|てもよい, listed whole.
        if w.base == "してもよい"
            && let Some(te) = soft.get_mut(w.start + 1)
        {
            *te = true;
        }
        for cut in 1..w.stem.min(w.len) {
            let (Some(head), Some(tail)) = (text.get(..cut), text.get(cut..)) else {
                continue;
            };
            // A kana word cut anywhere reads as words too (あ|なた,
            // いく|ら): the head has a kanji, or two chars, or is する's
            // stem (す|べき), and the tail two chars or a kanji (一年|中).
            // す only before べき: すてる isn't す|てる.
            let head_ok = head.iter().any(|&c| japanese_utils::is_kanji(c))
                || head.len() >= 2
                || matches!(head, ['し' | 'せ'])
                || (head == ['す'] && tail.first() == Some(&'べ'));
            let tail_ok = tail.len() >= 2 || tail.iter().any(|&c| japanese_utils::is_kanji(c));
            if !head_ok || !tail_ok {
                continue;
            }
            let head: String = head.iter().collect();
            let tail: String = tail.iter().collect();
            // The tail's longest word, looked up once if at all.
            let tail_cell = std::cell::OnceCell::new();
            let tail_match = || {
                tail_cell
                    .get_or_init(|| jmdict_core::lookup_longest_match(&tail, MAX_PATTERN_CHARS))
            };
            // A suffix or auxiliary takes any head (女|らしい, 春|めく), if no
            // word of its own is spelled the same (なる, 成る).
            let suffix = || {
                tail_match().as_ref().is_some_and(|(es, _)| {
                    let affix = |e: &&_| {
                        let c = segment::classes(e);
                        c.contains(Class::Suffix) || c.contains(Class::Auxiliary)
                    };
                    es.iter().any(affix)
                        && !es.iter().any(|e| {
                            let c = segment::classes(e);
                            !affix(e) && (c.contains(Class::Verb) || c.contains(Class::Adjective))
                        })
                })
            };
            if one_piece
                && cut < 2
                && !suffix()
                && segment::masu_stem_verbs(&head).is_empty()
                && !jmdict_core::lookup(&format!("{head}い"))
                    .iter()
                    .any(|e| segment::classes(e).contains(Class::Adjective))
            {
                continue;
            }
            let whole_head = jmdict_core::lookup_longest_match(&head, MAX_PATTERN_CHARS)
                .is_some_and(|(_, len)| len == cut)
                || masu_stem_of(&head)
                    .iter()
                    .any(|v| !jmdict_core::lookup(v).is_empty());
            // An い adjective's tail leaves no stray kana: やや|こしい isn't 腰 + い.
            let i_adjective = w.class == Class::Adjective && w.base.ends_with('い');
            let tail_reads = |n: usize| {
                let mut rest = tail.chars().skip(n);
                match (rest.next(), rest.next()) {
                    (Some(lone), None) => japanese_utils::is_kanji(lone),
                    _ => true,
                }
            };
            if whole_head
                && tail_match()
                    .as_ref()
                    .is_some_and(|(_, n)| !i_adjective || tail_reads(*n))
                && let Some(slot) = soft.get_mut(w.start + cut)
            {
                *slot = true;
            }
        }
    }
    soft
}

/// A sentence and its words, with where they let grammar start and end.
pub(crate) struct Text<'s> {
    pub(crate) sentence: &'s str,
    /// Its words, in order. They don't overlap, but leave gaps: digits,
    /// punctuation.
    pub(crate) words: &'s [Word],
    pub(crate) chars: Vec<char>,
    /// Byte offset of each char, and of the end.
    pub(crate) bytes: Vec<usize>,
    /// `edge[p]`: a pattern may end at char `p`. True between words,
    /// false inside one, but true again inside a conjugated word's ending
    /// (食べ|て|も…).
    pub(crate) edge: Vec<bool>,
    /// `starts[p]`: a pattern may start at char `p`: between words, and
    /// within a conjugated word's ending (行か|なければ, 来れ|ば).
    pub(crate) starts: Vec<bool>,
    /// `holder[p]`: the index of the word char `p` belongs to, if any.
    holder: Vec<Option<usize>>,
    /// `soft[p]`: char `p` is inside a word that is a compound there,
    /// both sides dictionary words (泳ぎ|方, 科学|的, 乗り|込んだ): a
    /// pattern for a compound's part (方, 的, 込む) may start or end
    /// there.
    pub(crate) soft: Vec<bool>,
}

impl<'s> Text<'s> {
    pub(crate) fn new(sentence: &'s str, words: &'s [Word]) -> Self {
        let chars: Vec<char> = sentence.chars().collect();
        let n = chars.len();
        let bytes: Vec<usize> = sentence
            .char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(sentence.len()))
            .collect();
        let mut edge = vec![true; n + 1];
        let mut starts = vec![true; n + 1];
        let mut holder = vec![None; n];
        for (i, w) in words.iter().enumerate() {
            let end = w.end();
            for p in w.start..end {
                if let Some(slot) = holder.get_mut(p) {
                    *slot = Some(i);
                }
                if p > w.start {
                    for v in [&mut edge, &mut starts] {
                        if let Some(slot) = v.get_mut(p) {
                            *slot = false;
                        }
                    }
                }
            }
            // A number's counter is where a point may start: 円もする of
            // 1000円もする, 代 of ２０代.
            let digits = leading_digits(&chars, w);
            if (1..w.len).contains(&digits) {
                for v in [&mut edge, &mut starts] {
                    if let Some(slot) = v.get_mut(w.start + digits) {
                        *slot = true;
                    }
                }
            }
            let ending = w.start + w.attach;
            for p in ending..end {
                if let Some(slot) = edge.get_mut(p) {
                    *slot = true;
                }
            }
            // A volitional's ending holds its row kana: 習|おう, so
            // おうと思う starts there. Only お, which the points spell
            // (not こう of 聞こう, which reads as こう "this way").
            let start_from = if w.reasons.contains(Reason::Volitional)
                && chars.get(w.start + w.stem) == Some(&'お')
            {
                w.start + w.stem
            } else {
                ending
            };
            for p in start_from..end {
                if let Some(slot) = starts.get_mut(p) {
                    *slot = true;
                }
            }
        }
        // ですか, ますよ… are words of their own, but a point ends on their
        // です or ます (お待ちですか), and their か is a point too.
        // には, では, とは and にも are one word, but their に, で, と, は and も are
        // particles each (では "well then" opens a clause: 交渉では is で|は).
        for (i, w) in words.iter().enumerate() {
            let text = surface(&chars, w);
            let inner = if w.len == 3
                && (text.starts_with("です") || text.starts_with("ます"))
                && text.ends_with(['か', 'よ', 'ね'])
            {
                Some((w.start + 2, text.ends_with('か')))
            } else if ["だが", "だから"].contains(&text.as_str())
                && i.checked_sub(1)
                    .and_then(|j| words.get(j))
                    .is_some_and(|v| v.end() == w.start)
            {
                // 予定だ|が, つもりだ|から: one word after a noun too, but a
                // point ends on its だ.
                Some((w.start + 1, false))
            } else if text == "いいね" {
                // JMdict's interjection "nice!": いい and the ね.
                Some((w.start + 2, true))
            } else if ["には", "では", "とは"].contains(&text.as_str())
                // Not the にも of a な adjective: あさはかにも "foolishly".
                || (text == "にも"
                    && !i.checked_sub(1).and_then(|j| words.get(j)).is_some_and(|v| {
                        v.end() == w.start
                            && v.entry.is_some_and(|e| {
                                let c = segment::classes(e);
                                c.contains(Class::NaAdjective) && !c.contains(Class::Noun)
                            })
                    }))
            {
                Some((w.start + 1, true))
            } else {
                None
            };
            if let Some((p, opens)) = inner {
                if let Some(slot) = edge.get_mut(p) {
                    *slot = true;
                }
                if opens && let Some(slot) = starts.get_mut(p) {
                    *slot = true;
                }
            }
        }
        let soft = soft_edges(&chars, words, n);
        Self {
            soft,
            sentence,
            words,
            chars,
            bytes,
            edge,
            starts,
            holder,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.chars.len()
    }

    pub(crate) fn edge(&self, p: usize) -> bool {
        self.edge.get(p).copied().unwrap_or(false)
    }

    pub(crate) fn in_word(&self, p: usize) -> bool {
        self.holder.get(p).is_some_and(Option::is_some)
    }

    /// The word char `p` belongs to.
    pub(crate) fn word_at(&self, p: usize) -> Option<&'s Word> {
        self.holder
            .get(p)
            .copied()
            .flatten()
            .and_then(|i| self.words.get(i))
    }

    /// The word starting at `p`.
    pub(crate) fn word_starting(&self, p: usize) -> Option<&'s Word> {
        self.word_at(p).filter(|w| w.start == p)
    }

    /// The word ending at `p`: its last char is the one before.
    pub(crate) fn word_ending(&self, p: usize) -> Option<&'s Word> {
        self.word_at(p.checked_sub(1)?).filter(|w| w.end() == p)
    }

    /// The word `p` is inside, past its start.
    pub(crate) fn word_around(&self, p: usize) -> Option<&'s Word> {
        self.word_at(p).filter(|w| w.start < p)
    }

    /// The words starting in `start..end`.
    pub(crate) fn words_in(&self, start: usize, end: usize) -> &'s [Word] {
        let from = self.words.partition_point(|w| w.start < start);
        let to = self.words.partition_point(|w| w.start < end);
        self.words.get(from..to).unwrap_or_default()
    }

    /// The words with a char in `start..end`.
    pub(crate) fn words_over(&self, start: usize, end: usize) -> &'s [Word] {
        let from = self.words.partition_point(|w| w.end() <= start);
        let to = self.words.partition_point(|w| w.start < end);
        self.words.get(from..to).unwrap_or_default()
    }

    pub(crate) fn soft(&self, p: usize) -> bool {
        self.soft.get(p).copied().unwrap_or(false)
    }

    pub(crate) fn soft_start(&self, p: usize) -> bool {
        self.soft(p) && self.in_word(p)
    }

    /// [`Self::can_end`], at a compound's inside.
    pub(crate) fn soft_end(&self, start: usize, end: usize) -> bool {
        end > start && self.soft(end) && (start..end).all(|p| self.in_word(p))
    }

    /// Whether a word ends at `p`.
    pub(crate) fn word_end(&self, p: usize) -> bool {
        self.word_ending(p).is_some()
    }

    /// Whether a word starts at `p` (not a conjugated ending inside one).
    pub(crate) fn word_start(&self, p: usize) -> bool {
        self.word_starting(p).is_some()
    }

    pub(crate) fn can_start(&self, p: usize) -> bool {
        self.starts.get(p).copied().unwrap_or(false) && self.in_word(p)
    }

    /// Whether a pattern from `start` may end at `end`: on an edge, and
    /// all of it within words (no punctuation inside).
    pub(crate) fn can_end(&self, start: usize, end: usize) -> bool {
        end > start && end <= self.len() && self.edge(end) && (start..end).all(|p| self.in_word(p))
    }

    pub(crate) fn from(&self, p: usize) -> Option<&'s str> {
        self.sentence.get(*self.bytes.get(p)?..)
    }

    /// Whether the text before `p` ends with `w`.
    pub(crate) fn before_is(&self, p: usize, w: &str) -> bool {
        let n = w.chars().count();
        p >= n && self.slice(p - n, p) == Some(w)
    }

    /// Whether the text from `p` starts with `w`.
    pub(crate) fn starts_at(&self, p: usize, w: &str) -> bool {
        self.from(p).is_some_and(|r| r.starts_with(w))
    }

    pub(crate) fn slice(&self, start: usize, end: usize) -> Option<&'s str> {
        self.sentence
            .get(*self.bytes.get(start)?..*self.bytes.get(end)?)
    }

    /// The text of `w`.
    pub(crate) fn word(&self, w: &Word) -> &'s str {
        self.slice(w.start, w.end()).unwrap_or_default()
    }

    /// Ends a sentence or a bracketed part, or a clause (、) unless
    /// `commas`: a slot doesn't reach past it (は実行され、テストが,
    /// は(実装対象によりますが).
    pub(crate) fn stop(&self, p: usize, commas: bool) -> bool {
        match self.chars.get(p) {
            Some('、' | '，') => !commas,
            Some(c) => "。！？!?\n()（）「」『』".contains(*c),
            None => false,
        }
    }

    /// The end of the quote opening at `p`, if one does, with no other
    /// bracket or sentence end in it.
    fn quote_end(&self, p: usize) -> Option<usize> {
        let close = match self.chars.get(p)? {
            '「' => '」',
            '『' => '』',
            _ => return None,
        };
        let end = (p + 1..self.len()).find(|&q| self.stop(q, true))?;
        (self.chars.get(end) == Some(&close)).then_some(end + 1)
    }

    /// Whether `piece` is written at `p`, ending on an edge; the end.
    pub(crate) fn literal_at(&self, p: usize, piece: &str) -> Option<usize> {
        let end = p + piece.chars().count();
        (self.slice(p, end)? == piece && self.can_end(p, end)).then_some(end)
    }

    /// Whether `piece` is at `p` as written or conjugated (しか〜ない with
    /// なかった), ending on an edge; the end.
    pub(crate) fn conjugated_at(&self, p: usize, piece: &str) -> Option<usize> {
        if let Some(end) = self.literal_at(p, piece) {
            return Some(end);
        }
        // A conjugation rewrites the ending only: the text starts like the
        // piece less its last char.
        let mut head = piece.chars();
        head.next_back();
        let rest = self.from(p)?;
        if !rest.starts_with(head.as_str()) {
            return None;
        }
        let mut deinflector = deinflect::Deinflector::default();
        let longest = (self.len() - p).min(MAX_PATTERN_CHARS);
        (1..=longest).rev().find_map(|n| {
            let end = p + n;
            if !self.can_end(p, end) {
                return None;
            }
            let surface = self.slice(p, end)?;
            deinflector.run(surface).any(|f| f == piece).then_some(end)
        })
    }

    /// The pieces of a slot pattern found from `start`, each as
    /// `(start, len)`: the first at `start`, each next one the nearest
    /// after a slot of one to [`MAX_SLOT_WORDS`] words. The last piece may
    /// be conjugated.
    pub(crate) fn slots_at(
        &self,
        start: usize,
        pieces: &[String],
        commas: bool,
    ) -> Option<Vec<(usize, usize)>> {
        let (first, rest) = pieces.split_first()?;
        let first_end = if rest.is_empty() {
            self.conjugated_at(start, first)?
        } else {
            self.literal_at(start, first)?
        };
        let mut spans = vec![(start, first_end - start)];
        let mut at = first_end;
        for (i, piece) in rest.iter().enumerate() {
            let last = i + 1 == rest.len();
            let mut found = None;
            // A quoted name fills the slot whole (略称を「中道」とする).
            let quoted = self.quote_end(at);
            for p in quoted.unwrap_or(at + 1)..self.len() {
                if quoted.is_some_and(|q| p > q)
                    || (quoted.is_none() && self.stop(p - 1, commas))
                    || self.words_in(at, p).len() > MAX_SLOT_WORDS
                {
                    break;
                }
                if !self.can_start(p) {
                    continue;
                }
                let end = if last {
                    self.conjugated_at(p, piece)
                } else {
                    self.literal_at(p, piece)
                };
                if let Some(end) = end {
                    found = Some((p, end));
                    break;
                }
            }
            let (p, end) = found?;
            spans.push((p, end - p));
            at = end;
        }
        Some(spans)
    }
}
