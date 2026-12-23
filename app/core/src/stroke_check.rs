//! Checks a drawn kanji against its KanjiVG strokes: which strokes match,
//! and which are misshapen, backwards, out of order, extra or missing.
//!
//! The drawing is first placed over the reference (same centre and size), so
//! drawing small or off-centre isn't a fault. With strokes missing, the
//! drawing's own centre and size mislead (三 without its last stroke is only
//! the top of the kanji), so several placements are tried and the one that
//! fits best is kept. Every stroke is resampled to [`SAMPLES`] points and
//! compared point by point, in grid units of KanjiVG's 109-unit square.

use kanjidic_types::{STROKE_SCALE, Stroke};

/// A point in grid units, y down.
pub type Point = (f64, f64);

/// Points each stroke is resampled to before comparing.
const SAMPLES: usize = 16;
/// Mean distance, in grid units, past which a matched stroke is misshapen.
const SHAPE_MAX: f64 = 13.0;
/// Mean distance past which a drawn stroke matches no reference stroke.
const MATCH_MAX: f64 = 30.0;
/// Reference strokes shorter than this (dots, ticks) have no direction to
/// get wrong.
const DIRECTION_MIN_LEN: f64 = 8.0;
/// How much closer the reversed stroke must be to count as drawn backwards.
const REVERSE_MARGIN: f64 = 3.0;
/// Added to the distance between a drawn and a reference stroke of
/// different positions, so near ties go to the order written.
const ORDER_TIE: f64 = 1.0;
/// What a [`Placement`] costs for resizing the drawing, per factor of e, and
/// for moving it, per grid unit; against the mean distance of its strokes.
/// Settles which stroke is missing when several would fit: a lone line at
/// the bottom of the pad is 二's second.
const RESIZE_COST: f64 = 3.0;
const MOVE_COST: f64 = 0.1;
/// Times the best placement is adjusted to the strokes it matched.
const ADJUST_ROUNDS: usize = 3;

/// What is wrong with one drawn stroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Issue {
    /// It matches no reference stroke.
    Extra,
    /// It is the right stroke, badly shaped or placed.
    Shape,
    /// It is drawn from its end to its start.
    Backwards,
    /// It comes before a stroke that should precede it.
    Order,
}

/// One drawn stroke, in drawing order.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnStroke {
    /// The reference stroke it was taken for, by index.
    pub matched: Option<usize>,
    pub issue: Option<Issue>,
}

/// The outcome of [`check`].
#[derive(Debug, Clone, PartialEq)]
pub struct StrokeCheck {
    pub drawn: Vec<DrawnStroke>,
    /// Reference strokes no drawn stroke matched, by index.
    pub missing: Vec<usize>,
}

impl StrokeCheck {
    /// The rating the drawing earns: Again (1) for a wrong or missing
    /// stroke, Hard (2) for strokes only out of order or backwards, Good (3)
    /// when every stroke is right.
    pub fn rating(&self) -> u8 {
        let issue = |i: Issue| self.drawn.iter().any(|s| s.issue == Some(i));
        if !self.missing.is_empty() || issue(Issue::Extra) || issue(Issue::Shape) {
            1
        } else if issue(Issue::Order) || issue(Issue::Backwards) {
            2
        } else {
            3
        }
    }

    /// Whether every stroke is right.
    pub fn is_clean(&self) -> bool {
        self.rating() == 3
    }

    /// What went wrong, one line per fault, strokes named by their number
    /// in the reference (as the pad shows them). Empty when clean.
    pub fn messages(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .drawn
            .iter()
            .filter_map(|s| {
                let n = s.matched? + 1;
                Some(match s.issue? {
                    Issue::Shape => format!("Stroke {n} is off"),
                    Issue::Backwards => format!("Stroke {n} is drawn backwards"),
                    Issue::Order => format!("Stroke {n} is out of order"),
                    Issue::Extra => return None,
                })
            })
            .collect();
        let extra = self
            .drawn
            .iter()
            .filter(|s| s.issue == Some(Issue::Extra))
            .count();
        match extra {
            0 => {}
            1 => out.push("One stroke too many".to_string()),
            n => out.push(format!("{n} strokes too many")),
        }
        match self.missing.as_slice() {
            [] => {}
            [j] => out.push(format!("Stroke {} is missing", j + 1)),
            many => {
                let list: Vec<String> = many.iter().map(|j| (j + 1).to_string()).collect();
                out.push(format!("Strokes {} are missing", list.join(", ")));
            }
        }
        out
    }
}

/// A reference stroke in grid units.
pub fn grid_points(stroke: &Stroke) -> Vec<Point> {
    let scale = f64::from(STROKE_SCALE);
    stroke
        .iter()
        .map(|&[x, y]| (f64::from(x) / scale, f64::from(y) / scale))
        .collect()
}

/// Checks `drawn` (grid units, in drawing order) against `reference`.
pub fn check(drawn: &[Vec<Point>], reference: &[Stroke]) -> StrokeCheck {
    let reference: Vec<Vec<Point>> = reference.iter().map(grid_points).collect();
    let refs: Vec<Vec<Point>> = reference.iter().map(|s| resample(s, SAMPLES)).collect();
    let mine: Vec<Vec<Point>> = drawn.iter().map(|s| resample(s, SAMPLES)).collect();
    let Match { costs, matched, .. } = best_match(drawn, &mine, &reference, &refs);
    let in_order = longest_increasing(&matched);

    let drawn: Vec<DrawnStroke> = matched
        .iter()
        .enumerate()
        .map(|(i, &m)| {
            let issue = match m {
                None => Some(Issue::Extra),
                Some(j) => {
                    let (fwd, back) = costs
                        .get(i)
                        .and_then(|row| row.get(j))
                        .copied()
                        .unwrap_or((f64::MAX, f64::MAX));
                    let long = reference
                        .get(j)
                        .is_some_and(|r| length(r) >= DIRECTION_MIN_LEN);
                    if fwd.min(back) > SHAPE_MAX {
                        Some(Issue::Shape)
                    } else if long && back + REVERSE_MARGIN < fwd {
                        Some(Issue::Backwards)
                    } else if !in_order.contains(&i) {
                        Some(Issue::Order)
                    } else {
                        None
                    }
                }
            };
            DrawnStroke { matched: m, issue }
        })
        .collect();
    let missing = (0..reference.len())
        .filter(|j| !matched.contains(&Some(*j)))
        .collect();
    StrokeCheck { drawn, missing }
}

/// The drawing's strokes taken for reference strokes, in one placement.
struct Match {
    /// Each drawn stroke against each reference stroke: (forward, backward).
    costs: Vec<Vec<(f64, f64)>>,
    matched: Vec<Option<usize>>,
    /// Mean distance of the drawn strokes to their matches, plus what the
    /// placement costs. Lower is better.
    score: f64,
}

/// The match of the best placement. `mine` and `refs` are `drawn` and
/// `reference` resampled.
fn best_match(
    drawn: &[Vec<Point>],
    mine: &[Vec<Point>],
    reference: &[Vec<Point>],
    refs: &[Vec<Point>],
) -> Match {
    let whole = Placement::over(drawn, reference);
    let mut best = match_placed(mine, refs, whole);
    // With every stroke there, the whole drawing lies over the whole kanji.
    if drawn.len() >= reference.len() {
        return best;
    }
    // Otherwise over the kanji without some stroke, or its first strokes, or
    // where it was drawn.
    let without = (0..reference.len()).map(|j| {
        let rest: Vec<Vec<Point>> = reference
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != j)
            .map(|(_, s)| s.clone())
            .collect();
        Placement::over(drawn, &rest)
    });
    let first = reference.get(..drawn.len()).unwrap_or(reference);
    let starts = [Placement::AS_DRAWN, Placement::over(drawn, first)];
    for start in starts.into_iter().chain(without) {
        let found = match_placed(mine, refs, start);
        if found.score < best.score {
            best = found;
        }
    }
    for _ in 0..ADJUST_ROUNDS {
        let Some(p) = Placement::onto_matches(mine, refs, &best) else {
            break;
        };
        let adjusted = match_placed(mine, refs, p);
        if adjusted.score >= best.score {
            break;
        }
        best = adjusted;
    }
    best
}

fn match_placed(mine: &[Vec<Point>], refs: &[Vec<Point>], placement: Placement) -> Match {
    let costs: Vec<Vec<(f64, f64)>> = mine
        .iter()
        .map(|d| {
            let d: Vec<Point> = d.iter().map(|&p| placement.apply(p)).collect();
            refs.iter()
                .map(|r| (mean_distance(&d, r), mean_distance_reversed(&d, r)))
                .collect()
        })
        .collect();
    let (matched, total) = assign(&costs);
    let score = total / mine.len().max(1) as f64 + placement.cost(mine);
    Match {
        costs,
        matched,
        score,
    }
}

/// Where the drawing is laid over the reference: scaled (evenly), then moved.
#[derive(Clone, Copy)]
struct Placement {
    scale: f64,
    by: Point,
}

impl Placement {
    const AS_DRAWN: Placement = Placement {
        scale: 1.0,
        by: (0.0, 0.0),
    };

    /// The one giving `drawn`'s box the centre and longer side of
    /// `reference`'s.
    fn over(drawn: &[Vec<Point>], reference: &[Vec<Point>]) -> Self {
        let (Some(d), Some(r)) = (bounds(drawn), bounds(reference)) else {
            return Self::AS_DRAWN;
        };
        let side = |b: Bounds| (b.max.0 - b.min.0).max(b.max.1 - b.min.1);
        // A drawing of a single dot has no size to scale.
        let scale = if side(d) < 1.0 {
            1.0
        } else {
            side(r) / side(d)
        };
        Self::taking(d.centre(), r.centre(), scale)
    }

    /// The one with this `scale` that takes `from` to `to`.
    fn taking(from: Point, to: Point, scale: f64) -> Self {
        Self {
            scale,
            by: (to.0 - from.0 * scale, to.1 - from.1 * scale),
        }
    }

    /// The one bringing the strokes of `found` closest to their matches
    /// (least squares). `None` when they have no size to go by.
    fn onto_matches(mine: &[Vec<Point>], refs: &[Vec<Point>], found: &Match) -> Option<Self> {
        let mut pairs: Vec<(Point, Point)> = Vec::new();
        for ((d, costs), m) in mine.iter().zip(&found.costs).zip(&found.matched) {
            let Some(j) = *m else { continue };
            let (r, &(fwd, back)) = (refs.get(j)?, costs.get(j)?);
            if back < fwd {
                pairs.extend(d.iter().copied().zip(r.iter().rev().copied()));
            } else {
                pairs.extend(d.iter().copied().zip(r.iter().copied()));
            }
        }
        let n = pairs.len() as f64;
        let mean = |of: fn(&(Point, Point)) -> Point| {
            let (x, y) = pairs
                .iter()
                .map(of)
                .fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
            (x / n, y / n)
        };
        let (from, to) = (mean(|p| p.0), mean(|p| p.1));
        let (mut along, mut size) = (0.0, 0.0);
        for (p, q) in &pairs {
            let (px, py) = (p.0 - from.0, p.1 - from.1);
            along += px * (q.0 - to.0) + py * (q.1 - to.1);
            size += px * px + py * py;
        }
        (size > 1.0 && along > 0.0).then(|| Self::taking(from, to, along / size))
    }

    fn apply(self, (x, y): Point) -> Point {
        (x * self.scale + self.by.0, y * self.scale + self.by.1)
    }

    /// How far this takes the drawing from where it was drawn.
    fn cost(self, drawn: &[Vec<Point>]) -> f64 {
        let moved = bounds(drawn).map_or(0.0, |b| dist(b.centre(), self.apply(b.centre())));
        RESIZE_COST * self.scale.ln().abs() + MOVE_COST * moved
    }
}

#[derive(Clone, Copy)]
struct Bounds {
    min: Point,
    max: Point,
}

impl Bounds {
    fn centre(self) -> Point {
        (
            (self.min.0 + self.max.0) / 2.0,
            (self.min.1 + self.max.1) / 2.0,
        )
    }
}

fn bounds(strokes: &[Vec<Point>]) -> Option<Bounds> {
    strokes.iter().flatten().fold(None, |b, &(x, y)| {
        Some(match b {
            None => Bounds {
                min: (x, y),
                max: (x, y),
            },
            Some(b) => Bounds {
                min: (b.min.0.min(x), b.min.1.min(y)),
                max: (b.max.0.max(x), b.max.1.max(y)),
            },
        })
    })
}

fn dist(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn length(points: &[Point]) -> f64 {
    segments(points).map(|(a, b)| dist(a, b)).sum()
}

/// Each pair of consecutive points.
fn segments(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    points.iter().copied().zip(points.iter().copied().skip(1))
}

/// `n` points spread evenly along `points`. A stroke with no length (a tap)
/// gives `n` copies of its point.
fn resample(points: &[Point], n: usize) -> Vec<Point> {
    let Some(&first) = points.first() else {
        return vec![];
    };
    let total = length(points);
    if total == 0.0 || n < 2 {
        return vec![first; n];
    }
    let step = total / (n - 1) as f64;
    let mut out = vec![first];
    let mut walked = 0.0;
    let mut target = step;
    for (a, b) in segments(points) {
        let seg = dist(a, b);
        while seg > 0.0 && walked + seg >= target && out.len() < n - 1 {
            let t = (target - walked) / seg;
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            target += step;
        }
        walked += seg;
    }
    out.push(points.last().copied().unwrap_or(first));
    out
}

fn mean_distance(a: &[Point], b: &[Point]) -> f64 {
    let n = a.len().min(b.len()).max(1);
    a.iter().zip(b).map(|(&p, &q)| dist(p, q)).sum::<f64>() / n as f64
}

fn mean_distance_reversed(a: &[Point], b: &[Point]) -> f64 {
    let n = a.len().min(b.len()).max(1);
    a.iter()
        .zip(b.iter().rev())
        .map(|(&p, &q)| dist(p, q))
        .sum::<f64>()
        / n as f64
}

/// Each drawn stroke's reference stroke, none further than [`MATCH_MAX`], so
/// that the total distance is the smallest possible; and that total, a
/// stroke without a match counting as [`MATCH_MAX`].
///
/// The Hungarian algorithm, a drawn stroke at a time, with a column per
/// reference stroke and one per drawn stroke for having no match. Row and
/// column 0 are its sentinels.
// Every index is a row up to `n` or a column up to `m`, the tables' sizes.
#[allow(clippy::indexing_slicing)]
fn assign(costs: &[Vec<(f64, f64)>]) -> (Vec<Option<usize>>, f64) {
    let n = costs.len();
    let refs = costs.first().map_or(0, Vec::len);
    let m = refs + n;
    let cost = |i: usize, j: usize| match costs.get(i).and_then(|row| row.get(j)) {
        // Stroke `i` written in order is `i` itself, or later by as many
        // strokes as are missing (earlier, by as many as are extra).
        Some(&(f, b)) => {
            let shifted = (i + refs).saturating_sub(n);
            let in_order = (i.min(shifted)..=i.max(shifted)).contains(&j);
            f.min(b) + if in_order { 0.0 } else { ORDER_TIE }
        }
        None => MATCH_MAX,
    };
    let (mut u, mut v) = (vec![0.0; n + 1], vec![0.0; m + 1]);
    // The row each column is given to.
    let mut row_of = vec![0usize; m + 1];
    for i in 1..=n {
        row_of[0] = i;
        let mut col = 0;
        let mut least = vec![f64::INFINITY; m + 1];
        let mut from = vec![0usize; m + 1];
        let mut used = vec![false; m + 1];
        while row_of[col] != 0 {
            used[col] = true;
            let row = row_of[col];
            let (mut delta, mut next) = (f64::INFINITY, 0);
            for j in 1..=m {
                if used[j] {
                    continue;
                }
                let c = cost(row - 1, j - 1) - u[row] - v[j];
                if c < least[j] {
                    least[j] = c;
                    from[j] = col;
                }
                if least[j] < delta {
                    delta = least[j];
                    next = j;
                }
            }
            for j in 0..=m {
                if used[j] {
                    u[row_of[j]] += delta;
                    v[j] -= delta;
                } else {
                    least[j] -= delta;
                }
            }
            col = next;
        }
        while col != 0 {
            row_of[col] = row_of[from[col]];
            col = from[col];
        }
    }
    let mut out = vec![None; n];
    let mut total = 0.0;
    for (j, &row) in row_of.iter().enumerate().skip(1) {
        if row != 0 {
            total += cost(row - 1, j - 1);
            out[row - 1] = (j <= refs).then(|| j - 1);
        }
    }
    (out, total)
}

/// The drawn strokes, by index, forming the longest run whose matched
/// reference strokes go up: those are in order, the others aren't.
fn longest_increasing(matched: &[Option<usize>]) -> Vec<usize> {
    let items: Vec<(usize, usize)> = matched
        .iter()
        .enumerate()
        .filter_map(|(i, m)| Some((i, (*m)?)))
        .collect();
    // best[k]: length of the longest run ending at items[k], and where it came from.
    let mut best: Vec<(usize, Option<usize>)> = Vec::with_capacity(items.len());
    for (k, &(_, j)) in items.iter().enumerate() {
        let prev = items
            .iter()
            .zip(&best)
            .take(k)
            .enumerate()
            .filter(|(_, ((_, pj), _))| *pj < j)
            .max_by_key(|(_, (_, (len, _)))| *len)
            .map(|(p, (_, (len, _)))| (p, *len));
        best.push(match prev {
            Some((p, len)) => (len + 1, Some(p)),
            None => (1, None),
        });
    }
    let mut at = best
        .iter()
        .enumerate()
        .max_by_key(|(_, (len, _))| *len)
        .map(|(k, _)| k);
    let mut run = Vec::new();
    while let Some(k) = at {
        if let Some(&(i, _)) = items.get(k) {
            run.push(i);
        }
        at = best.get(k).and_then(|b| b.1);
    }
    run.reverse();
    run
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reference stroke from grid points.
    fn stroke(points: &[(f64, f64)]) -> Stroke {
        let s = f64::from(STROKE_SCALE);
        points
            .iter()
            .map(|&(x, y)| [(x * s).round() as u8, (y * s).round() as u8])
            .collect()
    }

    /// 口: left side, top and right side, bottom.
    fn kuchi() -> Vec<Stroke> {
        vec![
            stroke(&[(25.0, 25.0), (25.0, 85.0)]),
            stroke(&[(25.0, 25.0), (85.0, 25.0), (85.0, 85.0)]),
            stroke(&[(25.0, 85.0), (85.0, 85.0)]),
        ]
    }

    /// The reference strokes drawn smaller, off-centre and a little shaky.
    fn drawn_like(reference: &[Stroke]) -> Vec<Vec<Point>> {
        reference
            .iter()
            .map(|s| {
                resample(&grid_points(s), 12)
                    .into_iter()
                    .enumerate()
                    .map(|(k, (x, y))| {
                        let wobble = if k % 2 == 0 { 1.0 } else { -1.0 };
                        (10.0 + x * 0.6 + wobble, 5.0 + y * 0.6)
                    })
                    .collect()
            })
            .collect()
    }

    fn issues(c: &StrokeCheck) -> Vec<Option<Issue>> {
        c.drawn.iter().map(|s| s.issue).collect()
    }

    #[test]
    fn a_faithful_drawing_is_clean_wherever_it_is() {
        let c = check(&drawn_like(&kuchi()), &kuchi());
        assert_eq!(issues(&c), [None, None, None]);
        assert!(c.missing.is_empty());
        assert_eq!(c.rating(), 3);
    }

    #[test]
    fn strokes_out_of_order_are_found() {
        let mut d = drawn_like(&kuchi());
        d.swap(1, 2);
        let c = check(&d, &kuchi());
        assert_eq!(c.drawn[1].matched, Some(2));
        assert_eq!(
            issues(&c)
                .iter()
                .filter(|i| **i == Some(Issue::Order))
                .count(),
            1
        );
        assert_eq!(c.rating(), 2);
    }

    #[test]
    fn a_stroke_drawn_backwards_is_found() {
        let mut d = drawn_like(&kuchi());
        d[2].reverse();
        let c = check(&d, &kuchi());
        assert_eq!(issues(&c), [None, None, Some(Issue::Backwards)]);
        assert_eq!(c.rating(), 2);
    }

    #[test]
    fn a_missing_stroke_is_found() {
        let mut d = drawn_like(&kuchi());
        d.remove(2);
        let c = check(&d, &kuchi());
        assert_eq!(c.missing, [2]);
        assert_eq!(c.rating(), 1);
    }

    /// 三: top, middle, bottom.
    fn san() -> Vec<Stroke> {
        vec![
            stroke(&[(25.0, 25.0), (82.0, 23.0)]),
            stroke(&[(31.0, 54.0), (76.0, 52.0)]),
            stroke(&[(14.0, 89.0), (95.0, 87.0)]),
        ]
    }

    /// The missing stroke is named even when the drawing is a different
    /// size or shape without it, and the others aren't blamed.
    #[test]
    fn any_missing_stroke_is_the_one_named() {
        for reference in [san(), kuchi()] {
            for j in 0..reference.len() {
                let mut d = drawn_like(&reference);
                d.remove(j);
                let c = check(&d, &reference);
                assert_eq!(c.missing, [j]);
                assert_eq!(issues(&c), [None, None], "without {j}");
            }
        }
    }

    #[test]
    fn a_scribble_matches_nothing() {
        let mut d = drawn_like(&kuchi());
        // Inside the drawing's box, so it doesn't change the fit.
        d.push(vec![(30.0, 30.0), (55.0, 55.0), (30.0, 55.0), (55.0, 30.0)]);
        let c = check(&d, &kuchi());
        assert_eq!(c.drawn[3].issue, Some(Issue::Extra));
        assert_eq!(c.rating(), 1);
    }

    #[test]
    fn a_tap_is_a_dot() {
        let dot = vec![stroke(&[(50.0, 50.0)])];
        let c = check(&[vec![(70.0, 20.0)]], &dot);
        assert_eq!(issues(&c), [None]);
    }

    #[test]
    fn messages_name_strokes_as_the_pad_numbers_them() {
        let mut d = drawn_like(&kuchi());
        d[2].reverse();
        d.remove(0);
        let c = check(&d, &kuchi());
        assert_eq!(
            c.messages(),
            ["Stroke 3 is drawn backwards", "Stroke 1 is missing"]
        );
        assert!(check(&drawn_like(&kuchi()), &kuchi()).messages().is_empty());
    }

    #[test]
    fn resampling_spreads_points_evenly() {
        let r = resample(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], 5);
        assert_eq!(r.len(), 5);
        for (p, q) in r.iter().zip([
            (0.0, 0.0),
            (5.0, 0.0),
            (10.0, 0.0),
            (10.0, 5.0),
            (10.0, 10.0),
        ]) {
            assert!(dist(*p, q) < 1e-9, "{p:?} vs {q:?}");
        }
    }

    #[test]
    fn reference_points_are_in_grid_units() {
        assert_eq!(
            grid_points(&vec![[58, 60], [217, 1]]),
            [(29.0, 30.0), (108.5, 0.5)]
        );
    }

    #[test]
    fn the_longest_run_in_order_is_kept() {
        assert_eq!(
            longest_increasing(&[Some(0), Some(2), Some(1), Some(3)]),
            [0, 2, 3]
        );
        assert_eq!(longest_increasing(&[None, Some(1), Some(0)]), [2]);
    }
}

/// Over every kanji of a real `kanjidic.bin`: `KANJIDIC_BIN=… cargo test
/// --release -p yomeru-core real_strokes -- --ignored --nocapture`. Prints
/// how often a sloppy faithful drawing passes and each fault is caught.
#[cfg(all(test, not(target_arch = "wasm32")))]
// A measurement: printing the rates is its output.
#[allow(clippy::print_stderr)]
mod real {
    use super::*;

    /// `reference` drawn small and off-centre, each stroke nudged a little
    /// and every point shaky, like a hand on a phone.
    fn sloppy(reference: &[Stroke], rng: &mut fastrand::Rng) -> Vec<Vec<Point>> {
        let mut jitter = |amount: f64| (rng.f64() * 2.0 - 1.0) * amount;
        let (scale, dx, dy) = (0.6 + jitter(0.1), 15.0 + jitter(10.0), 10.0 + jitter(10.0));
        reference
            .iter()
            .map(|s| {
                let (nx, ny) = (jitter(3.0), jitter(3.0));
                resample(&grid_points(s), 10)
                    .into_iter()
                    .map(|(x, y)| {
                        let (x, y) = (x + nx + jitter(1.5), y + ny + jitter(1.5));
                        (dx + x * scale, dy + y * scale)
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    #[ignore]
    fn real_strokes() {
        let path = std::env::var("KANJIDIC_BIN").expect("KANJIDIC_BIN");
        kanjidic_core::init_from_bytes(&std::fs::read(path).unwrap()).unwrap();
        let mut rng = fastrand::Rng::with_seed(7);
        let (mut n, mut clean, mut swap, mut back, mut backs, mut gone) = (0, 0, 0, 0, 0, 0);
        let (mut named, mut two, mut twos) = (0, 0, 0);
        let mut failures = Vec::new();
        let mut misnamed = Vec::new();
        for k in ('\u{4e00}'..='\u{9fff}').filter_map(|c| Some((c, kanjidic_core::strokes_for(c)?)))
        {
            let (kanji, reference) = k;
            if reference.len() < 2 {
                continue;
            }
            n += 1;
            let d = sloppy(&reference, &mut rng);
            let c = check(&d, &reference);
            if c.is_clean() {
                clean += 1;
            } else if failures.len() < 15 {
                failures.push(format!("{kanji}: {:?} missing {:?}", c.drawn, c.missing));
            }

            let i = rng.usize(..reference.len() - 1);
            let mut swapped = d.clone();
            swapped.swap(i, i + 1);
            if check(&swapped, &reference)
                .drawn
                .iter()
                .any(|s| s.issue == Some(Issue::Order))
            {
                swap += 1;
            }

            if let Some(j) =
                (0..reference.len()).find(|&j| length(&grid_points(&reference[j])) >= 30.0)
            {
                backs += 1;
                let mut reversed = d.clone();
                reversed[j].reverse();
                if check(&reversed, &reference).drawn[j].issue == Some(Issue::Backwards) {
                    back += 1;
                }
            }

            let mut dropped = d.clone();
            let j = rng.usize(..reference.len());
            dropped.remove(j);
            let c = check(&dropped, &reference);
            if !c.missing.is_empty() {
                gone += 1;
            }
            if c.missing == [j] && c.drawn.iter().all(|s| s.issue.is_none()) {
                named += 1;
            } else if misnamed.len() < 25 {
                misnamed.push(format!("{kanji} without {}: {:?}", j + 1, c.messages()));
            }

            if reference.len() > 4 {
                twos += 1;
                let a = rng.usize(..dropped.len());
                dropped.remove(a);
                let mut want = [j, if a >= j { a + 1 } else { a }];
                want.sort_unstable();
                if check(&dropped, &reference).missing == want {
                    two += 1;
                }
            }
        }
        let pct = |a: usize, b: usize| 100.0 * a as f64 / b.max(1) as f64;
        eprintln!("{n} kanji");
        eprintln!("clean when faithful: {:.1}%", pct(clean, n));
        eprintln!("swap caught: {:.1}%", pct(swap, n));
        eprintln!("backwards caught: {:.1}% of {backs}", pct(back, backs));
        eprintln!("missing caught: {:.1}%", pct(gone, n));
        eprintln!("the missing one named: {:.1}%", pct(named, n));
        eprintln!("two missing named: {:.1}% of {twos}", pct(two, twos));
        for f in failures.iter().chain(&misnamed) {
            eprintln!("  {f}");
        }
        assert!(pct(clean, n) >= 99.0, "faithful drawings flagged");
        assert!(pct(named, n) >= 99.0 && pct(two, twos) >= 99.0);
        assert!(pct(swap, n) >= 99.0 && pct(back, backs) >= 99.0 && pct(gone, n) >= 99.0);
    }
}
