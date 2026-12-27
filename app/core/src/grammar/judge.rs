//! What a typed training answer is worth: the example's blank or sentence
//! read with the dictionary.

use std::collections::HashMap;

use tracing::warn;

use super::blank::{Blank, BlankVerdict, BlankWord, WordSlip, blank_verdict, form_slip};
use super::{Example, Gaps, GrammarEntry, Verdict, plain, sentence_diff, sentence_gaps, stray};
use crate::platform::DictClient;

/// What an answer is judged against.
#[derive(Clone, Copy)]
pub struct Judge<'a> {
    pub dict: &'a dyn DictClient,
    pub point: &'a GrammarEntry,
    pub example: &'a Example,
}

impl Judge<'_> {
    /// Checks `answer` in the blank of `example`: the answer as the blank takes
    /// it, and what it is worth.
    pub async fn blank(&self, answer: &str) -> (String, BlankVerdict) {
        let Some(blank) = Blank::of(self.example) else {
            return (answer.to_owned(), BlankVerdict::Unchecked);
        };
        match BlankWord::of(self.example) {
            Some(word) => self.in_wide_blank(&blank, &word, answer).await,
            None => self.in_blank(&blank, answer).await,
        }
    }

    /// Checks an answer that holds the word before the point too: the word, in
    /// the form the point goes after, then the rest as if it alone were asked.
    async fn in_wide_blank(
        &self,
        narrow: &Blank,
        word: &BlankWord,
        answer: &str,
    ) -> (String, BlankVerdict) {
        let typed = word.blank.fit(answer);
        if word.blank.matches(&typed, self.example) {
            return (typed, BlankVerdict::Right);
        }
        let words = self
            .dict
            .sentence_words(&word.base)
            .await
            .unwrap_or_default();
        let entries = self
            .dict
            .lookup_many(&word.base_forms(&words))
            .await
            .unwrap_or_default();
        let ways = word.spellings(&words, &entries);
        let rests = word.rests(&typed, &ways);
        if rests.iter().any(|r| narrow.matches(r, self.example)) {
            return (typed, BlankVerdict::Right);
        }
        // Before the stem: 高いすぎる starts with the 高 of 高すぎる too.
        if let Some(after) = word.after_base(&typed, &ways) {
            let (_, verdict) = self.in_blank(narrow, after).await;
            if verdict.has_point() {
                let verdict = if word.takes_base() {
                    verdict
                } else {
                    BlankVerdict::Word(WordSlip::Form)
                };
                return (typed, verdict);
            }
        }
        let mut last = None;
        for rest in rests {
            let (_, verdict) = self.in_blank(narrow, rest).await;
            if verdict.has_point() {
                return (typed, verdict);
            }
            last.get_or_insert(verdict);
        }
        if let Some(verdict) = last {
            return (typed, verdict);
        }
        let whole = self.in_blank(&word.blank, &typed).await;
        if whole.1 == BlankVerdict::Right {
            return whole;
        }
        let bare = word.is_bare_point(&typed);
        if typed != word.point() && word.has_word(&typed, &ways) {
            if word.ends_with_point(&typed) {
                return (typed, BlankVerdict::Word(WordSlip::Form));
            }
        } else {
            // The point alone, or after another word: only the word is asked.
            let (_, alone) = self.in_blank(narrow, &typed).await;
            if alone.has_point() {
                let slip = if bare {
                    WordSlip::Missing
                } else {
                    WordSlip::Other
                };
                return (typed, BlankVerdict::Word(slip));
            }
        }
        whole
    }

    /// Checks `answer` in `blank`, one of `example`.
    async fn in_blank(&self, blank: &Blank, answer: &str) -> (String, BlankVerdict) {
        let fitted = blank.fit(answer);
        if blank.matches(&fitted, self.example) {
            return (fitted, BlankVerdict::Right);
        }
        let filled = blank.fill(&fitted);
        let reference = plain(&self.example.ja);
        // まえに for 前に: the same words, compared by their readings.
        if let (Ok(a), Ok(b)) = (
            self.dict.sentence_words(&filled).await,
            self.dict.sentence_words(&reference).await,
        ) && sentence_diff(&filled, Some(&a), &reference, Some(&b), false).marks() == 0
        {
            return (fitted, BlankVerdict::Right);
        }
        let id = self.point.id.as_str();
        let verdict = match (
            self.dict.grammar_check(id, &filled).await,
            self.dict.grammar_check(id, &blank.fill("")).await,
        ) {
            (Ok(found), Ok(empty)) => match blank_verdict(found, &empty) {
                // The rest of the sentence isn't the answer's.
                BlankVerdict::RightPoint | BlankVerdict::Misused(..) => {
                    if let Some(slip) = form_slip(&self.point.pattern, &blank.mark, &fitted) {
                        BlankVerdict::Slip(slip)
                    } else if let Some(s) = blank.extra_kana(&fitted) {
                        BlankVerdict::Stray(s)
                    } else {
                        self.stray(&filled).await
                    }
                }
                v => v,
            },
            (Err(e), _) | (_, Err(e)) => {
                warn!("grammar_check({id}) failed: {e}");
                BlankVerdict::Unchecked
            }
        };
        (fitted, verdict)
    }

    /// Checks `answer` as the whole sentence of `example`: the point has to be
    /// there, then the reference's words, in their roles ([`sentence_gaps`]).
    pub async fn sentence(&self, answer: &str) -> BlankVerdict {
        let reference = plain(&self.example.ja);
        let same = |s: &str| sentence_diff(answer, None, s, None, false).marks() == 0;
        if same(&reference) || self.example.also.iter().any(|a| same(a)) {
            return BlankVerdict::Right;
        }
        match self
            .dict
            .grammar_check(self.point.id.as_str(), answer)
            .await
        {
            Ok(v) => match blank_verdict(v, &Verdict::NotFound) {
                BlankVerdict::RightPoint => match self.gaps(answer).await {
                    Some(g) if !g.is_empty() => BlankVerdict::Differs(g),
                    _ => self.stray(answer).await,
                },
                v => v,
            },
            Err(e) => {
                warn!("grammar_check({}) failed: {e}", self.point.id);
                BlankVerdict::Unchecked
            }
        }
    }

    /// The verdict on `answer`, which has the point: right, unless a typing slip
    /// shows against the sentence of `example` and each of its `also`.
    async fn stray(&self, answer: &str) -> BlankVerdict {
        let Ok(theirs) = self.dict.sentence_words(answer).await else {
            return BlankVerdict::RightPoint;
        };
        let mut found = None;
        for s in std::iter::once(plain(&self.example.ja)).chain(self.example.also.iter().cloned()) {
            let Ok(ours) = self.dict.sentence_words(&s).await else {
                return BlankVerdict::RightPoint;
            };
            match stray(answer, &theirs, &s, &ours) {
                Some(left) => found = Some(left),
                None => return BlankVerdict::RightPoint,
            }
        }
        found.map_or(BlankVerdict::RightPoint, BlankVerdict::Stray)
    }

    /// What `answer` lacks of the reference; `None` when its words can't be had.
    async fn gaps(&self, answer: &str) -> Option<Gaps> {
        let sentences = [answer.to_owned(), plain(&self.example.ja)]
            .into_iter()
            .chain(self.example.also.iter().cloned());
        let mut words = HashMap::new();
        for s in sentences {
            match self.dict.sentence_words(&s).await {
                Ok(w) => {
                    words.insert(s, w);
                }
                Err(e) => warn!("sentence_words failed: {e}"),
            }
        }
        sentence_gaps(answer, self.example, |s| words.get(s).map(Vec::as_slice))
    }
}
