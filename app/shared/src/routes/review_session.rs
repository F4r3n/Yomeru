//! The session the word, kanji and grammar review tabs run: which card is on
//! screen, saving its rating, taking the last one back, and which load of the
//! cards still counts. What a card shows stays with each tab.

use dioxus::prelude::*;

use crate::drill_log;
use crate::idb::{get_all_cards, put_card_logged};
use crate::settings::load as load_settings;
use crate::srs::{ReviewOutcome, apply_review, now_ms, rating_from_u8};
use crate::sync::schedule_sync;
use crate::types::{CardStatus, ReviewKind, ReviewLog, SrsCard};

use super::review_common::{Answered, undo_answer};

/// A review session; `R` is what the recap keeps of an answered card.
///
/// A handle to signals, one per value rather than one for all: revealing a
/// card must not re-run what depends on the card alone (its dictionary entry,
/// the drawing on it).
pub(crate) struct ReviewSession<R: 'static> {
    pub cards: Signal<Vec<SrsCard>>,
    /// The card on screen; past the last one, the recap shows.
    pub idx: Signal<usize>,
    pub show_back: Signal<bool>,
    pub started: Signal<bool>,
    /// A drill replays trouble cards without touching their schedule: ratings
    /// feed the recap and the drill counts, nothing else.
    pub drill: Signal<bool>,
    pub results: Signal<Vec<R>>,
    /// "Next card due in …", for the start screen and the recap.
    pub next_due: Signal<Option<String>>,
    /// An answer is being saved or taken back. The card only moves on once
    /// the write lands, so a second press must not rate it again.
    pub saving: Signal<bool>,
    /// The rating of the card on screen couldn't be saved.
    pub save_failed: Signal<bool>,
    /// The last answer, while it can still be taken back. Only one: undo
    /// steps back a single card.
    last_answer: Signal<Option<Answered>>,
    /// Bumped by every load, and by what makes one in flight out of date.
    load_gen: Signal<u32>,
}

// Not derived: that would ask the same of `R`.
impl<R> Clone for ReviewSession<R> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<R> Copy for ReviewSession<R> {}

/// The calling tab's session, empty until it loads cards.
pub(crate) fn use_review_session<R: 'static>() -> ReviewSession<R> {
    use_hook(ReviewSession::new)
}

impl<R: 'static> ReviewSession<R> {
    fn new() -> Self {
        Self {
            cards: Signal::new(Vec::new()),
            idx: Signal::new(0),
            show_back: Signal::new(false),
            started: Signal::new(false),
            drill: Signal::new(false),
            results: Signal::new(Vec::new()),
            next_due: Signal::new(None),
            saving: Signal::new(false),
            save_failed: Signal::new(false),
            last_answer: Signal::new(None),
            load_gen: Signal::new(0),
        }
    }

    /// Marks the start of a load and returns its number. Loads overlap (a sync
    /// lands during one): before writing anything after an await, a load
    /// checks [`Self::is_current`], and stops if it isn't.
    pub fn begin_load(mut self) -> u32 {
        let generation = *self.load_gen.peek() + 1;
        self.load_gen.set(generation);
        generation
    }

    pub fn is_current(self, generation: u32) -> bool {
        *self.load_gen.peek() == generation
    }

    /// Puts `cards` up for review, at the start screen.
    pub fn reset(mut self, cards: Vec<SrsCard>) {
        self.cards.set(cards);
        self.idx.set(0);
        self.show_back.set(false);
        self.started.set(false);
        self.drill.set(false);
        self.results.set(Vec::new());
        self.next_due.set(None);
        self.save_failed.set(false);
        self.last_answer.set(None);
    }

    /// Shows the first card. A load still in flight is dropped: it would
    /// throw the user back to the start screen.
    pub fn start(mut self) {
        self.begin_load();
        self.started.set(true);
    }

    /// Starts a drill of `cards`.
    pub fn start_drill(mut self, cards: Vec<SrsCard>) {
        self.reset(cards);
        self.drill.set(true);
        self.start();
    }

    /// Whether a card is on screen, for the keyboard shortcuts.
    pub fn on_card(self) -> bool {
        *self.started.peek() && *self.idx.peek() < self.cards.peek().len()
    }

    /// The card on screen when it can be rated: its answer showing and no
    /// save under way. Queued shortcut presses run after the card has moved
    /// on, and must not land on the next one before it has been seen.
    pub fn ratable(self) -> Option<SrsCard> {
        if *self.saving.peek() || !*self.show_back.peek() {
            return None;
        }
        self.cards.peek().get(*self.idx.peek()).cloned()
    }

    /// Rates the card on screen and moves on. If the save fails the card
    /// stays, to be rated again.
    ///
    /// `on_saved` runs once a scheduled review is saved (not for a drill), and
    /// `of_tab` picks the cards the recap's next due time is about.
    pub fn rate(
        mut self,
        rating: u8,
        result: Option<R>,
        of_tab: impl Fn(&SrsCard) -> bool + 'static,
        on_saved: impl FnOnce(&ReviewOutcome) + 'static,
    ) {
        let Some(card) = self.ratable() else {
            return;
        };
        if *self.drill.peek() {
            // Counted card by card, so walking away mid-drill still credits
            // what was practised.
            let row = drill_log::record_drill(&card, rating);
            self.advance(None, row, result);
            return;
        }
        self.saving.set(true);
        self.save_failed.set(false);
        spawn(async move {
            let outcome = apply_review(&card, rating_from_u8(rating), now_ms(), &load_settings());
            let row = drill_log::answer(&card, rating, ReviewKind::Review);
            let (ReviewOutcome::Rescheduled(next) | ReviewOutcome::Graduated(next)) = &outcome;
            let saved = put_card_logged(next, &row).await;
            if self.settle(saved, card, row, result) {
                schedule_sync();
                on_saved(&outcome);
                // The length is read before the await: a guard held across it
                // would panic on a write to `cards` in the meantime.
                let over = *self.idx.peek() >= self.cards.peek().len();
                if over {
                    match get_all_cards().await {
                        Ok(mut all) => {
                            all.retain(of_tab);
                            self.next_due.set(next_due_message(&all, now_ms()));
                        }
                        Err(e) => warn!("get_all_cards for next-due summary failed: {e}"),
                    }
                }
            }
            // Last, so an undo can't run before the summary lands.
            self.saving.set(false);
        });
    }

    /// Moves on from `card` if its answer was saved, else says it wasn't.
    /// Returns whether it was.
    fn settle(
        mut self,
        saved: Result<(), String>,
        card: SrsCard,
        row: ReviewLog,
        result: Option<R>,
    ) -> bool {
        match saved {
            Ok(()) => {
                self.advance(Some(card), row, result);
                true
            }
            Err(e) => {
                warn!("saving the review of {} failed: {e}", card.id);
                self.save_failed.set(true);
                false
            }
        }
    }

    /// Notes the answer just given and shows the next card. `prev` is the card
    /// before it, `None` for a drill.
    fn advance(mut self, prev: Option<SrsCard>, row: ReviewLog, result: Option<R>) {
        let answered = Answered {
            prev,
            row,
            idx: *self.idx.peek(),
            results: self.results.peek().len(),
        };
        self.last_answer.set(Some(answered));
        if let Some(r) = result {
            self.results.write().push(r);
        }
        self.idx += 1;
        self.show_back.set(false);
    }

    pub fn can_undo(self) -> bool {
        *self.started.read() && self.last_answer.read().is_some()
    }

    /// Takes back the last answer, and steps back to its card, question side
    /// up. `on_undone` runs once that is done.
    pub fn undo(mut self, on_undone: impl FnOnce() + 'static) {
        if *self.saving.peek() || !*self.started.peek() {
            return;
        }
        let Some(last) = self.last_answer.peek().clone() else {
            return;
        };
        // The session goes on: a load begun by the recap's Done no longer
        // applies.
        self.begin_load();
        self.saving.set(true);
        spawn(async move {
            match undo_answer(&last).await {
                Ok(()) => {
                    self.step_back(&last);
                    on_undone();
                }
                Err(e) => warn!("undo of {} failed: {e}", last.row.card_id),
            }
            self.saving.set(false);
        });
    }

    fn step_back(mut self, last: &Answered) {
        self.last_answer.set(None);
        self.results.write().truncate(last.results);
        self.idx.set(last.idx);
        self.show_back.set(false);
        self.save_failed.set(false);
        self.next_due.set(None);
    }
}

/// "Next card due in …" for the cards a tab reviews; callers pass only their
/// own kind (words, kanji or grammar).
pub(crate) fn next_due_message(cards: &[SrsCard], now: f64) -> Option<String> {
    let next = cards
        .iter()
        .filter(|c| matches!(c.status, CardStatus::Active) && c.due_ms > now)
        .map(|c| c.due_ms)
        .fold(f64::INFINITY, f64::min);
    if next.is_finite() {
        let mins = ((next - now) / 60_000.0).round() as i64;
        Some(if mins < 60 {
            format!("Next card due in {mins} min")
        } else {
            format!("Next card due in {} hr", (mins / 60).max(1))
        })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `f` on a started session of three kanji cards, inside a Dioxus
    /// runtime (signals need one).
    fn with_session(f: impl FnOnce(ReviewSession<u8>)) {
        let dom = VirtualDom::new(|| rsx! {});
        dom.in_scope(ScopeId::ROOT, || {
            let s = ReviewSession::new();
            s.reset(
                "日月火"
                    .chars()
                    .map(|k| SrsCard::new_kanji(k, 0.0))
                    .collect(),
            );
            s.start();
            f(s);
        });
    }

    /// Reveals the card on screen and answers it, the save ending in `saved`.
    fn answer(mut s: ReviewSession<u8>, rating: u8, saved: Result<(), String>) -> bool {
        s.show_back.set(true);
        let card = s.ratable().expect("a card on screen");
        let row = drill_log::answer(&card, rating, ReviewKind::Review);
        s.settle(saved, card, row, Some(rating))
    }

    #[test]
    fn a_saved_answer_moves_on() {
        with_session(|s| {
            assert!(answer(s, 3, Ok(())));
            assert_eq!(*s.idx.peek(), 1);
            assert_eq!(*s.results.peek(), [3]);
            assert!(!*s.show_back.peek());
            assert!(s.can_undo());
        });
    }

    #[test]
    fn a_failed_save_keeps_the_card() {
        with_session(|s| {
            assert!(!answer(s, 3, Err("disk full".into())));
            assert_eq!(*s.idx.peek(), 0);
            assert!(s.results.peek().is_empty());
            assert!(*s.show_back.peek() && *s.save_failed.peek());
            assert!(!s.can_undo());
            // Rated again, it counts once.
            assert!(answer(s, 3, Ok(())));
            assert_eq!((*s.idx.peek(), s.results.peek().len()), (1, 1));
        });
    }

    #[test]
    fn a_failed_save_leaves_the_answer_before_it_to_undo() {
        with_session(|s| {
            answer(s, 3, Ok(()));
            answer(s, 1, Err("disk full".into()));
            let last = s.last_answer.peek().clone().expect("the first answer");
            s.step_back(&last);
            assert_eq!(*s.idx.peek(), 0);
            assert!(s.results.peek().is_empty());
            assert!(!*s.save_failed.peek() && !s.can_undo());
        });
    }

    #[test]
    fn only_a_revealed_card_not_being_saved_is_rated() {
        with_session(|mut s| {
            assert!(s.ratable().is_none());
            s.show_back.set(true);
            assert!(s.ratable().is_some());
            s.saving.set(true);
            assert!(s.ratable().is_none());
        });
    }

    #[test]
    fn a_load_is_dropped_by_a_newer_one_and_by_a_start() {
        with_session(|s| {
            let first = s.begin_load();
            let second = s.begin_load();
            assert!(!s.is_current(first) && s.is_current(second));
            s.start();
            assert!(!s.is_current(second));
        });
    }

    #[test]
    fn a_drill_starts_afresh() {
        with_session(|s| {
            answer(s, 3, Ok(()));
            s.start_drill(vec![SrsCard::new_kanji('水', 0.0)]);
            assert!(*s.drill.peek() && s.on_card());
            assert!(s.results.peek().is_empty() && !s.can_undo());
            s.reset(Vec::new());
            assert!(!*s.drill.peek() && !s.on_card());
        });
    }
}
