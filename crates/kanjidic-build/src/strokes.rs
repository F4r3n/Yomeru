//! KanjiVG → each kanji's strokes as polylines, in writing order.
//!
//! Every `<path>` of a kanji is one stroke, in document order. Their `d`
//! attributes only use `M m C c S s`; the curves are flattened, simplified and
//! rounded to [`STROKE_SCALE`] steps of KanjiVG's 109-unit grid.

use anyhow::{bail, Context, Result};
use kanjidic_types::{Stroke, STROKE_SCALE};
use quick_xml::events::Event;
use quick_xml::Reader;

use crate::kanjivg::{attr, kanji_from_id};
use std::collections::HashMap;

/// Largest gap between flattened points, in grid units, before simplifying.
const STEP: f32 = 1.0;
/// How far, in grid units, simplifying may move the line.
const TOLERANCE: f32 = 0.3;

type Point = (f32, f32);

/// Each kanji's strokes, kanji only (no kana or symbols), skipping the
/// stylistic variants (`kvg:kanji_08a9e-Kaisho`).
pub fn parse_strokes(raw: &[u8]) -> Result<HashMap<char, Vec<Stroke>>> {
    let mut reader = Reader::from_reader(raw);
    let mut buf = Vec::new();
    let mut out = HashMap::new();
    let mut literal: Option<char> = None;
    let mut strokes: Vec<Stroke> = Vec::new();

    loop {
        match reader.read_event_into(&mut buf)? {
            Event::Start(e) if e.name().as_ref() == "kanji" => {
                literal = attr(&e, "id")
                    .and_then(|id| kanji_from_id(&id))
                    .filter(|&c| japanese_utils::is_kanji(c));
                strokes.clear();
            }
            Event::End(e) if e.name().as_ref() == "kanji" => {
                if let Some(k) = literal.take() {
                    out.insert(k, std::mem::take(&mut strokes));
                }
            }
            Event::Empty(e) if literal.is_some() && e.name().as_ref() == "path" => {
                let d = attr(&e, "d").context("stroke without d")?;
                let points = flatten(&d).with_context(|| format!("stroke {d:?}"))?;
                strokes.push(quantize(&simplify(&points)));
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(out)
}

/// The numbers and command letters of a path's `d`, in order. Handles the
/// SVG shorthands `1-2` (two numbers) and `.5.5` (0.5 and 0.5).
fn tokens(d: &str) -> Result<Vec<Token>> {
    let mut out = Vec::new();
    let mut num = String::new();
    let flush = |num: &mut String, out: &mut Vec<Token>| -> Result<()> {
        if !num.is_empty() {
            out.push(Token::Num(
                num.parse().with_context(|| format!("number {num:?}"))?,
            ));
            num.clear();
        }
        Ok(())
    };
    for c in d.chars() {
        match c {
            '0'..='9' => num.push(c),
            '.' => {
                if num.contains('.') {
                    flush(&mut num, &mut out)?;
                }
                num.push(c);
            }
            '-' => {
                if !num.ends_with('e') {
                    flush(&mut num, &mut out)?;
                }
                num.push(c);
            }
            'e' if !num.is_empty() => num.push(c),
            ',' | ' ' | '\t' | '\n' | '\r' => flush(&mut num, &mut out)?,
            c if c.is_ascii_alphabetic() => {
                flush(&mut num, &mut out)?;
                out.push(Token::Cmd(c));
            }
            c => bail!("unexpected {c:?}"),
        }
    }
    flush(&mut num, &mut out)?;
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token {
    Cmd(char),
    Num(f32),
}

/// The path's points, curves flattened to segments at most [`STEP`] long
/// (measured on the control polygon, which is never shorter than the curve).
fn flatten(d: &str) -> Result<Vec<Point>> {
    let mut tokens = tokens(d)?.into_iter().peekable();
    let mut points: Vec<Point> = Vec::new();
    let mut cur: Point = (0.0, 0.0);
    // The last curve's second control point, for `S` to mirror.
    let mut last_ctrl: Option<Point> = None;
    let mut cmd = None;
    while let Some(&next) = tokens.peek() {
        if let Token::Cmd(c) = next {
            cmd = Some(c);
            tokens.next();
            continue;
        }
        let c = cmd.context("number before any command")?;
        let arity = match c.to_ascii_uppercase() {
            'M' => 2,
            'S' => 4,
            'C' => 6,
            _ => bail!("unsupported command {c:?}"),
        };
        let mut args = [0.0f32; 6];
        for a in args.iter_mut().take(arity) {
            *a = match tokens.next() {
                Some(Token::Num(n)) => n,
                _ => bail!("{c:?} is missing arguments"),
            };
        }
        let base = if c.is_ascii_lowercase() {
            cur
        } else {
            (0.0, 0.0)
        };
        let at = |x: f32, y: f32| (base.0 + x, base.1 + y);
        let [a0, a1, a2, a3, a4, a5] = args;
        match arity {
            2 => {
                cur = at(a0, a1);
                points.push(cur);
                last_ctrl = None;
                // Further pairs after a move are line-tos; none occur in KanjiVG.
                cmd = Some(if c == 'm' { 'l' } else { 'L' });
            }
            _ => {
                let (c1, c2, end) = if arity == 6 {
                    (at(a0, a1), at(a2, a3), at(a4, a5))
                } else {
                    let c1 = last_ctrl.map_or(cur, |p| (2.0 * cur.0 - p.0, 2.0 * cur.1 - p.1));
                    (c1, at(a0, a1), at(a2, a3))
                };
                cubic(&mut points, cur, c1, c2, end);
                cur = end;
                last_ctrl = Some(c2);
            }
        }
    }
    if points.is_empty() {
        bail!("empty path");
    }
    Ok(points)
}

/// Append the cubic from `p0` (already in `points`) to `p3`.
fn cubic(points: &mut Vec<Point>, p0: Point, p1: Point, p2: Point, p3: Point) {
    let polygon = dist(p0, p1) + dist(p1, p2) + dist(p2, p3);
    let n = (polygon / STEP).ceil().max(1.0) as usize;
    for k in 1..=n {
        let t = k as f32 / n as f32;
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        points.push((
            a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0,
            a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1,
        ));
    }
}

fn dist(a: Point, b: Point) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Distance from `p` to the segment `a`–`b`.
fn segment_dist(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if len2 == 0.0 {
        return dist(p, a);
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
    dist(p, (a.0 + t * dx, a.1 + t * dy))
}

/// Ramer–Douglas–Peucker: the fewest points staying within [`TOLERANCE`].
fn simplify(points: &[Point]) -> Vec<Point> {
    fn keep(points: &[Point], out: &mut Vec<Point>) {
        let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
            return;
        };
        let inner = points.len().saturating_sub(2);
        let far = points
            .iter()
            .enumerate()
            .skip(1)
            .take(inner)
            .map(|(i, &p)| (i, segment_dist(p, first, last)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match (far, far.and_then(|(i, _)| points.split_at_checked(i + 1))) {
            (Some((i, d)), Some((head, _))) if d > TOLERANCE => {
                keep(head, out);
                keep(points.get(i..).unwrap_or_default(), out);
            }
            _ => out.push(last),
        }
    }
    let mut out: Vec<Point> = points.first().copied().into_iter().collect();
    if points.len() > 1 {
        keep(points, &mut out);
    }
    out
}

/// Points rounded to [`STROKE_SCALE`] steps, clamped to the grid, without
/// consecutive repeats. A dot (`kvg:00021-s2`) keeps a single point.
fn quantize(points: &[Point]) -> Stroke {
    let max = f32::from(u8::MAX);
    let q = |v: f32| (v * f32::from(STROKE_SCALE)).round().clamp(0.0, max) as u8;
    let mut out: Stroke = points.iter().map(|&(x, y)| [q(x), q(y)]).collect();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_split_on_signs_and_second_dots() {
        assert_eq!(
            tokens("M54.5,15.79c0-6.07.5.25").unwrap(),
            [
                Token::Cmd('M'),
                Token::Num(54.5),
                Token::Num(15.79),
                Token::Cmd('c'),
                Token::Num(0.0),
                Token::Num(-6.07),
                Token::Num(0.5),
                Token::Num(0.25),
            ]
        );
    }

    #[test]
    fn a_straight_curve_simplifies_to_its_ends() {
        let pts = flatten("M10,10C20,10,30,10,40,10").unwrap();
        assert!(pts.len() > 2);
        assert_eq!(quantize(&simplify(&pts)), [[20, 20], [80, 20]]);
    }

    #[test]
    fn relative_curves_are_from_the_current_point() {
        let pts = flatten("M10,10c0,10,0,20,0,30").unwrap();
        let end = *pts.last().unwrap();
        assert!(dist(end, (10.0, 40.0)) < 1e-4);
    }

    #[test]
    fn repeated_arguments_continue_the_command() {
        let pts = flatten("M0,0c0,1,0,2,0,3 0,1,0,2,0,3").unwrap();
        assert!(dist(*pts.last().unwrap(), (0.0, 6.0)) < 1e-4);
    }

    #[test]
    fn smooth_curves_mirror_the_last_control_point() {
        // The mirrored control point keeps the line straight.
        let pts = flatten("M0,0C0,10,0,20,0,30s0,20,0,30").unwrap();
        assert!(pts.iter().all(|p| p.0.abs() < 1e-4));
        assert!(dist(*pts.last().unwrap(), (0.0, 60.0)) < 1e-4);
    }

    #[test]
    fn a_curve_keeps_its_bend() {
        let pts = simplify(&flatten("M10,10C10,50,50,50,50,10").unwrap());
        assert!(pts.len() > 3);
        let deviation = pts
            .windows(2)
            .map(|w| dist(w[0], w[1]))
            .fold(0.0f32, f32::max);
        assert!(deviation < 20.0);
    }

    #[test]
    fn unsupported_commands_fail() {
        assert!(flatten("M0,0L5,5").is_err());
    }

    const SAMPLE: &str = r#"<kanjivg xmlns:kvg='http://kanjivg.tagaini.net'>
<kanji id="kvg:kanji_04e8c">
<g id="kvg:04e8c" kvg:element="二">
	<path id="kvg:04e8c-s1" d="M29,30c5,1,40,-1,50,-1"/>
	<g id="kvg:04e8c-g1">
		<path id="kvg:04e8c-s2" d="M13,81c8,1,72,0,82,-1"/>
	</g>
</g>
</kanji>
<kanji id="kvg:kanji_04e8c-Kaisho">
<g id="kvg:04e8c-Kaisho" kvg:element="二">
	<path id="kvg:04e8c-Kaisho-s1" d="M0,0c1,1,1,1,1,1"/>
</g>
</kanji>
<kanji id="kvg:kanji_03042">
<g id="kvg:03042" kvg:element="あ">
	<path id="kvg:03042-s1" d="M0,0c1,1,1,1,1,1"/>
</g>
</kanji>
</kanjivg>"#;

    #[test]
    fn one_stroke_per_path_in_order_kanji_only() {
        let map = parse_strokes(SAMPLE.as_bytes()).unwrap();
        assert_eq!(map.len(), 1);
        let ni = &map[&'二'];
        assert_eq!(ni.len(), 2);
        assert_eq!(ni[0][0], [58, 60]);
        assert_eq!(ni[1][0], [26, 162]);
    }
}

/// On the real KanjiVG: `KANJIVG_XML=kanjivg.xml cargo test -p kanjidic-build
/// --release real_kanjivg -- --ignored --nocapture`.
#[cfg(test)]
mod real {
    use super::*;

    #[test]
    #[ignore]
    fn real_kanjivg() {
        let path = std::env::var("KANJIVG_XML").expect("KANJIVG_XML");
        let map = parse_strokes(&std::fs::read(path).unwrap()).unwrap();
        let strokes: usize = map.values().map(Vec::len).sum();
        let points: usize = map.values().flatten().map(Vec::len).sum();
        let bytes: usize = map
            .values()
            .map(|s| postcard::to_allocvec(s).unwrap().len())
            .sum();
        eprintln!(
            "{} kanji, {strokes} strokes, {points} points, {bytes} bytes",
            map.len()
        );
        assert!(map.len() > 6000);
        assert_eq!(map[&'二'].len(), 2);
        assert_eq!(map[&'語'].len(), 14);
    }
}
