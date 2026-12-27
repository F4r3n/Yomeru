//! A grammar training session: a few points, each asked on several of its
//! examples, spaced apart. Which question comes next; nothing here touches
//! a card's schedule.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

/// The most new points one session teaches: each brings a lesson and three
/// questions.
pub const MAX_NEW: usize = 20;
/// Right answers after which a point leaves the session.
const RIGHT_NEEDED: u32 = 2;
/// Sentences after which a point leaves whatever the answers, so a hard one
/// can't trap the session.
const MAX_ASKED: u32 = 4;
/// Questions between a miss and the sentence it adds.
const RETRY_GAP: usize = 3;

/// Whether a session teaches points or practises them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrainMode {
    /// Points not in the deck: a lesson and an easy question each, then the
    /// questions of [`Self::Practise`].
    Discover,
    /// Points of the deck.
    Practise,
}

/// How many points a session takes, of those picked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionSize {
    Three,
    #[default]
    Five,
    Ten,
    /// Every one, up to [`MAX_NEW`] in Discover.
    All,
}

impl SessionSize {
    pub const EACH: [Self; 4] = [Self::Three, Self::Five, Self::Ten, Self::All];

    /// The points a session of `mode` takes when `picked` are.
    pub fn of(self, mode: TrainMode, picked: usize) -> usize {
        let most = match (self, mode) {
            (Self::Three, _) => 3,
            (Self::Five, _) => 5,
            (Self::Ten, _) => 10,
            (Self::All, TrainMode::Discover) => MAX_NEW,
            (Self::All, TrainMode::Practise) => picked,
        };
        picked.min(most)
    }
}

/// What the user writes in [`TrainMode::Practise`]; Discover asks only
/// blanks, a whole sentence being too much for a point just met.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnswerWith {
    /// The point, in its sentence.
    Blank,
    /// A point's blanks until one is right, then whole sentences.
    #[default]
    StepUp,
    /// The sentence, from its English.
    Whole,
}

/// What the session shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The point explained, with one example.
    Lesson,
    /// The question right after the lesson, its formation shown. Counts for
    /// nothing.
    Easy,
    Question,
    /// Asked for with "Another example": in the point's tally, but it
    /// neither replaces nor adds a question.
    Extra,
}

/// One screen of the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrainCard {
    /// Index in [`TrainSession::points`].
    pub point: usize,
    pub step: Step,
    /// Index of the example in the point's.
    pub example: usize,
    /// The whole sentence is to be written, not the blank filled.
    pub whole: bool,
}

/// A point to train, as [`TrainSession::new`] takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrainInput {
    pub seq: u32,
    /// How many examples the point has.
    pub examples: usize,
    /// Sessions the point was trained in before: the examples start after
    /// the ones those asked.
    pub trained: u32,
    /// The example to start on instead, for a session that goes on from
    /// another ([`TrainPoint::next_example`]).
    pub resume: Option<usize>,
}

/// A point of the session and how it went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrainPoint {
    pub seq: u32,
    examples: usize,
    /// The next example to show.
    pub next_example: usize,
    /// Questions answered, extra ones included.
    pub asked: u32,
    pub right: u32,
    /// The same, for [`Step::Question`]s only.
    scheduled: u32,
    scheduled_right: u32,
}

impl TrainPoint {
    /// Every question answered right.
    pub fn solid(&self) -> bool {
        self.right == self.asked
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrainSession {
    pub points: Vec<TrainPoint>,
    with: AnswerWith,
    queue: VecDeque<(usize, Step)>,
    current: Option<TrainCard>,
}

impl TrainSession {
    /// A session on `inputs`, in their order, at its first screen. Points
    /// with no example are left out.
    pub fn new(mode: TrainMode, with: AnswerWith, inputs: &[TrainInput]) -> Self {
        let points: Vec<TrainPoint> = inputs
            .iter()
            .filter(|i| i.examples > 0)
            .map(|i| TrainPoint {
                seq: i.seq,
                examples: i.examples,
                next_example: match mode {
                    // The lesson and the easy question take the last two,
                    // so the questions are the ones a first practice asks
                    // and the next session goes on from there.
                    TrainMode::Discover => i.examples.saturating_sub(2),
                    TrainMode::Practise => {
                        i.resume
                            .unwrap_or((i.trained as usize).wrapping_mul(RIGHT_NEEDED as usize))
                            % i.examples
                    }
                },
                asked: 0,
                right: 0,
                scheduled: 0,
                scheduled_right: 0,
            })
            .collect();
        let mut queue = VecDeque::new();
        if mode == TrainMode::Discover {
            for p in 0..points.len() {
                queue.push_back((p, Step::Lesson));
                queue.push_back((p, Step::Easy));
            }
        }
        // One round per right answer needed: a point's sentences are as far
        // apart as the session allows.
        for _ in 0..RIGHT_NEEDED {
            queue.extend((0..points.len()).map(|p| (p, Step::Question)));
        }
        let mut s = Self {
            points,
            with: match mode {
                TrainMode::Discover => AnswerWith::Blank,
                TrainMode::Practise => with,
            },
            queue,
            current: None,
        };
        s.advance();
        s
    }

    /// The screen shown; `None` once the session is over.
    pub fn current(&self) -> Option<TrainCard> {
        self.current
    }

    /// Screens left after this one, as things stand.
    pub fn left(&self) -> usize {
        self.queue.len()
    }

    /// Takes the answer to the question shown, then moves on: to a sentence
    /// on the same point with `another`, else to the next screen.
    pub fn answer(&mut self, right: bool, another: bool) {
        let Some(card) = self.current else {
            return;
        };
        self.tally(card, right);
        if another {
            self.queue.push_front((card.point, Step::Extra));
        }
        self.advance();
    }

    /// Asks the question shown on the point's next example instead, nothing
    /// counted.
    pub fn swap(&mut self) {
        if let Some(c) = self.current {
            self.queue.push_front((c.point, c.step));
            self.advance();
        }
    }

    /// Leaves a [`Step::Lesson`], which has no answer.
    pub fn lesson_read(&mut self) {
        if self.current.is_some_and(|c| c.step == Step::Lesson) {
            self.advance();
        }
    }

    /// Ends the session here.
    pub fn stop(&mut self) {
        self.queue.clear();
        self.current = None;
    }

    fn tally(&mut self, card: TrainCard, right: bool) {
        let Some(p) = self.points.get_mut(card.point) else {
            return;
        };
        if matches!(card.step, Step::Question | Step::Extra) {
            p.asked += 1;
            p.right += u32::from(right);
        }
        if card.step != Step::Question {
            return;
        }
        p.scheduled += 1;
        p.scheduled_right += u32::from(right);
        let wanted = RIGHT_NEEDED
            .saturating_sub(p.scheduled_right)
            .min(MAX_ASKED.saturating_sub(p.scheduled)) as usize;
        let mine = (card.point, Step::Question);
        while self.queue.iter().filter(|q| **q == mine).count() < wanted {
            let after = self
                .queue
                .iter()
                .rposition(|q| *q == mine)
                .map_or(0, |i| i + 1);
            let at = (after + RETRY_GAP).min(self.queue.len());
            self.queue.insert(at, mine);
        }
    }

    fn advance(&mut self) {
        let with = self.with;
        self.current = self.queue.pop_front().and_then(|(point, step)| {
            let p = self.points.get_mut(point)?;
            let example = p.next_example;
            p.next_example = (example + 1) % p.examples;
            Some(TrainCard {
                point,
                step,
                example,
                whole: match with {
                    AnswerWith::Blank => false,
                    AnswerWith::StepUp => p.right > 0,
                    AnswerWith::Whole => true,
                },
            })
        });
    }
}

/// A point of the deck a session could take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub seq: u32,
    /// Sessions it was trained in.
    pub trained: u32,
    /// Times it was forgotten in reviews.
    pub forgotten: u32,
}

/// The `size` points to practise next: the least trained first, then the most
/// forgotten in reviews, then in the order given. Sessions on the same
/// range so go through all of it.
pub fn pick_practice(mut points: Vec<Candidate>, size: usize) -> Vec<Candidate> {
    points.sort_by_key(|c| (c.trained, std::cmp::Reverse(c.forgotten)));
    points.truncate(size);
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(n: u32) -> Vec<TrainInput> {
        (0..n)
            .map(|seq| TrainInput {
                seq,
                examples: 6,
                trained: 0,
                resume: None,
            })
            .collect()
    }

    /// The screens of a session, `right` judging each question.
    fn play(
        mut s: TrainSession,
        right: impl Fn(&TrainCard) -> bool,
    ) -> (TrainSession, Vec<TrainCard>) {
        let mut seen = Vec::new();
        while let Some(c) = s.current() {
            seen.push(c);
            assert!(seen.len() < 100, "the session never ends");
            if c.step == Step::Lesson {
                s.lesson_read();
            } else {
                s.answer(right(&c), false);
            }
        }
        (s, seen)
    }

    #[test]
    fn each_point_comes_twice_on_different_examples() {
        let (s, seen) = play(
            TrainSession::new(TrainMode::Practise, AnswerWith::Blank, &inputs(5)),
            |_| true,
        );
        assert_eq!(seen.len(), 10);
        let order: Vec<_> = seen.iter().map(|c| c.point).collect();
        assert_eq!(order, [0, 1, 2, 3, 4, 0, 1, 2, 3, 4]);
        for p in 0..5 {
            let ex: Vec<_> = seen
                .iter()
                .filter(|c| c.point == p)
                .map(|c| c.example)
                .collect();
            assert_eq!(ex, [0, 1]);
        }
        assert!(s.points.iter().all(|p| p.solid() && p.asked == 2));
    }

    #[test]
    fn a_miss_adds_a_sentence_and_four_is_the_most() {
        // Point 0 missed on its first sentence only.
        let (s, seen) = play(
            TrainSession::new(TrainMode::Practise, AnswerWith::Blank, &inputs(5)),
            |c| c.point != 0 || c.example != 0,
        );
        assert_eq!(seen.len(), 11);
        assert_eq!((s.points[0].right, s.points[0].asked), (2, 3));
        assert!(!s.points[0].solid());
        // Never back to back.
        assert!(seen.windows(2).all(|w| w[0].point != w[1].point));

        let (s, seen) = play(
            TrainSession::new(TrainMode::Practise, AnswerWith::Blank, &inputs(5)),
            |c| c.point != 0,
        );
        let ex: Vec<_> = seen
            .iter()
            .filter(|c| c.point == 0)
            .map(|c| c.example)
            .collect();
        assert_eq!(ex, [0, 1, 2, 3]);
        assert_eq!((s.points[0].right, s.points[0].asked), (0, 4));

        // One point alone still ends.
        let (_, seen) = play(
            TrainSession::new(TrainMode::Practise, AnswerWith::Blank, &inputs(1)),
            |_| false,
        );
        assert_eq!(seen.len(), 4);
    }

    #[test]
    fn discover_teaches_first_then_asks_other_examples() {
        let (s, seen) = play(
            TrainSession::new(TrainMode::Discover, AnswerWith::Blank, &inputs(2)),
            |c| c.step != Step::Easy,
        );
        let steps: Vec<_> = seen.iter().map(|c| (c.point, c.step, c.example)).collect();
        assert_eq!(
            steps,
            [
                (0, Step::Lesson, 4),
                (0, Step::Easy, 5),
                (1, Step::Lesson, 4),
                (1, Step::Easy, 5),
                (0, Step::Question, 0),
                (1, Step::Question, 0),
                (0, Step::Question, 1),
                (1, Step::Question, 1),
            ]
        );
        // The easy question counts for nothing.
        assert!(s.points.iter().all(|p| p.solid() && p.asked == 2));
    }

    #[test]
    fn another_example_comes_at_once_and_only_adds_to_the_tally() {
        let mut s = TrainSession::new(TrainMode::Practise, AnswerWith::Blank, &inputs(3));
        s.answer(true, true);
        let c = s.current().unwrap();
        assert_eq!((c.point, c.step, c.example), (0, Step::Extra, 1));
        s.answer(false, false);
        assert_eq!(s.current().unwrap().point, 1);
        assert_eq!(s.left(), 4);
        assert_eq!((s.points[0].right, s.points[0].asked), (1, 2));
    }

    #[test]
    fn the_next_session_starts_on_other_examples() {
        let start = |trained| {
            let i = TrainInput {
                seq: 1,
                examples: 6,
                trained,
                resume: None,
            };
            TrainSession::new(TrainMode::Practise, AnswerWith::Blank, &[i])
                .current()
                .unwrap()
                .example
        };
        assert_eq!([0, 1, 2, 3].map(start), [0, 2, 4, 0]);
        let none = TrainInput {
            seq: 1,
            examples: 0,
            trained: 0,
            resume: None,
        };
        assert!(
            TrainSession::new(TrainMode::Practise, AnswerWith::Blank, &[none])
                .current()
                .is_none()
        );
    }

    #[test]
    fn a_point_steps_up_once_its_blank_is_right() {
        let whole = |with, right: fn(&TrainCard) -> bool| -> Vec<bool> {
            let s = TrainSession::new(TrainMode::Practise, with, &inputs(1));
            play(s, right).1.iter().map(|c| c.whole).collect()
        };
        assert_eq!(whole(AnswerWith::StepUp, |_| true), [false, true]);
        // The first blank missed: another blank, then the whole sentence,
        // which stays one when missed.
        assert_eq!(
            whole(AnswerWith::StepUp, |c| c.example != 0),
            [false, false, true]
        );
        assert_eq!(
            whole(AnswerWith::StepUp, |c| !c.whole),
            [false, true, true, true]
        );
        assert_eq!(whole(AnswerWith::Whole, |_| true), [true, true]);
        assert_eq!(whole(AnswerWith::Blank, |_| true), [false, false]);
        // A point just taught only gets blanks.
        let s = TrainSession::new(TrainMode::Discover, AnswerWith::Whole, &inputs(2));
        assert!(play(s, |_| true).1.iter().all(|c| !c.whole));
    }

    #[test]
    fn a_swapped_question_counts_for_nothing() {
        let mut s = TrainSession::new(TrainMode::Practise, AnswerWith::Blank, &inputs(2));
        s.swap();
        let c = s.current().unwrap();
        assert_eq!((c.point, c.step, c.example), (0, Step::Question, 1));
        assert_eq!((s.left(), s.points[0].asked), (3, 0));
    }

    #[test]
    fn a_retry_goes_on_from_the_session() {
        let s = TrainSession::new(TrainMode::Practise, AnswerWith::Blank, &inputs(1));
        let (s, _) = play(s, |c| c.example != 0);
        let next = TrainInput {
            resume: Some(s.points[0].next_example),
            ..inputs(1)[0]
        };
        let s = TrainSession::new(TrainMode::Practise, AnswerWith::Blank, &[next]);
        assert_eq!(s.current().unwrap().example, 3);
    }

    #[test]
    fn stopping_ends_the_session() {
        let mut s = TrainSession::new(TrainMode::Practise, AnswerWith::Blank, &inputs(3));
        s.answer(true, false);
        s.stop();
        assert!(s.current().is_none());
        assert_eq!(s.points.iter().map(|p| p.asked).sum::<u32>(), 1);
    }

    #[test]
    fn practice_takes_the_least_trained_then_the_most_forgotten() {
        let c = |seq, trained, forgotten| Candidate {
            seq,
            trained,
            forgotten,
        };
        let picked = |size| -> Vec<u32> {
            let all = vec![
                c(1, 1, 9),
                c(2, 0, 0),
                c(3, 0, 2),
                c(4, 0, 0),
                c(5, 2, 0),
                c(6, 1, 0),
            ];
            pick_practice(all, size).iter().map(|c| c.seq).collect()
        };
        assert_eq!(picked(5), [3, 2, 4, 1, 6]);
        assert_eq!(picked(3), [3, 2, 4]);
        assert_eq!(picked(6), [3, 2, 4, 1, 6, 5]);
    }

    #[test]
    fn a_session_takes_its_size_or_what_there_is() {
        let of = |mode, picked| SessionSize::EACH.map(|s| s.of(mode, picked));
        assert_eq!(of(TrainMode::Discover, 40), [3, 5, 10, MAX_NEW]);
        assert_eq!(of(TrainMode::Practise, 40), [3, 5, 10, 40]);
        assert_eq!(of(TrainMode::Discover, 4), [3, 4, 4, 4]);
        assert_eq!(of(TrainMode::Practise, 0), [0; 4]);
    }
}
