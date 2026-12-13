//! The pad a kanji writing card is drawn on. Strokes are kept in KanjiVG's
//! 109-unit grid, so they lie over the reference strokes ([`Stroke`]) shown
//! once the card is revealed, with the stroke order replayed.

use dioxus::prelude::*;
use kanjidic_types::{STROKE_SCALE, Stroke};

/// The pad's side in CSS pixels; `.draw-pad` in the theme matches it.
const PAD_PX: f64 = 280.0;
/// KanjiVG's grid, the pad's viewBox.
const GRID: f64 = 109.0;
/// Smallest move, in grid units, that adds a point.
const MIN_STEP: f64 = 0.8;
/// Seconds between two reference strokes in the replay.
const REPLAY_STEP: f64 = 0.6;

/// A point in grid units.
pub(crate) type Point = (f64, f64);

/// `points` as an SVG `points` list. A lone point is doubled so its round
/// cap draws a dot.
fn svg_points(points: &[Point]) -> String {
    let mut out: Vec<String> = points
        .iter()
        .map(|(x, y)| format!("{x:.1},{y:.1}"))
        .collect();
    if let [only] = out.as_slice() {
        out.push(only.clone());
    }
    out.join(" ")
}

/// A reference stroke in grid units.
fn grid_points(stroke: &Stroke) -> Vec<Point> {
    let scale = f64::from(STROKE_SCALE);
    stroke
        .iter()
        .map(|&[x, y]| (f64::from(x) / scale, f64::from(y) / scale))
        .collect()
}

/// Draws `strokes` with mouse, pen or finger until `revealed`; then shows
/// them under `reference` (the kanji's strokes, if KanjiVG has it),
/// replaying its stroke order. With `guide`, the reference shows faintly
/// under the drawing all along, to trace. The caller clears `strokes` for
/// each card.
#[component]
pub(crate) fn DrawPad(
    strokes: Signal<Vec<Vec<Point>>>,
    revealed: bool,
    reference: Option<Vec<Stroke>>,
    #[props(default)] guide: bool,
) -> Element {
    let mut drawing = use_signal(|| false);
    // Bumped to restart the replay.
    let mut replay = use_signal(|| 0u32);

    let at = |e: &PointerEvent| {
        let p = e.element_coordinates();
        let to_grid = |v: f64| (v / PAD_PX * GRID).clamp(0.0, GRID);
        (to_grid(p.x), to_grid(p.y))
    };
    let mut end = move || drawing.set(false);

    let reference: Vec<Vec<Point>> = reference.iter().flatten().map(grid_points).collect();
    let drawn = strokes.read().clone();
    let class = if revealed {
        "draw-pad revealed"
    } else {
        "draw-pad"
    };

    rsx! {
        div { class: "draw-pad-wrap",
            div {
                class,
                onpointerdown: move |e| {
                    if revealed {
                        return;
                    }
                    e.prevent_default();
                    drawing.set(true);
                    strokes.write().push(vec![at(&e)]);
                },
                onpointermove: move |e| {
                    if !*drawing.peek() {
                        return;
                    }
                    let p = at(&e);
                    let mut s = strokes.write();
                    if let Some(last) = s.last_mut() {
                        let far = last
                            .last()
                            .is_none_or(|q| (p.0 - q.0).hypot(p.1 - q.1) >= MIN_STEP);
                        if far {
                            last.push(p);
                        }
                    }
                },
                onpointerup: move |_| end(),
                onpointerleave: move |_| end(),
                onpointercancel: move |_| end(),
                svg {
                    view_box: "0 0 109 109",
                    "aria-hidden": "true",
                    line { class: "guide", x1: "54.5", y1: "0", x2: "54.5", y2: "109" }
                    line { class: "guide", x1: "0", y1: "54.5", x2: "109", y2: "54.5" }
                    if guide && !revealed {
                        g { class: "trace",
                            for s in reference.iter() {
                                polyline { points: svg_points(s) }
                            }
                        }
                    }
                    if revealed {
                        g { key: "{replay}", class: "reference",
                            for (i, s) in reference.iter().enumerate() {
                                polyline {
                                    "pathLength": "1",
                                    style: "animation-delay: {i as f64 * REPLAY_STEP}s;",
                                    points: svg_points(s),
                                }
                            }
                        }
                    }
                    g { class: "drawn",
                        for s in drawn.iter() {
                            polyline { points: svg_points(s) }
                        }
                    }
                    if revealed {
                        g { class: "stroke-nums",
                            for (i, s) in reference.iter().enumerate() {
                                if let Some(&(x, y)) = s.first() {
                                    text { x: "{x - 3.0:.1}", y: "{y - 2.0:.1}", "{i + 1}" }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "row draw-pad-actions",
                if revealed {
                    if !reference.is_empty() {
                        button { class: "link", onclick: move |_| replay += 1, "Replay stroke order" }
                    }
                } else {
                    button {
                        class: "link",
                        disabled: drawn.is_empty(),
                        onclick: move |_| {
                            strokes.write().pop();
                        },
                        "Undo stroke"
                    }
                    button {
                        class: "link",
                        disabled: drawn.is_empty(),
                        onclick: move |_| strokes.write().clear(),
                        "Clear"
                    }
                }
            }
        }
    }
}

/// Practice outside review: draw `kanji`, then Check shows its strokes over
/// the drawing, and Again clears it. Nothing is graded or scheduled.
#[component]
pub(crate) fn DrawPractice(kanji: char) -> Element {
    let mut strokes = use_signal(Vec::<Vec<Point>>::new);
    let mut checked = use_signal(|| false);
    let mut guide = use_signal(|| false);
    let reference = use_resource(move || async move {
        match crate::dict::kanji_strokes(kanji).await {
            Ok(s) => s,
            Err(e) => {
                log::warn!("[yomeru] kanji_strokes({kanji}) failed: {e}");
                None
            }
        }
    });
    let Some(reference) = reference.read().clone() else {
        return rsx! { div { class: "loading", "Loading strokes…" } };
    };
    if reference.is_none() {
        return rsx! { div { class: "muted", "No stroke data for {kanji}." } };
    }
    let is_checked = *checked.read();
    rsx! {
        div { class: "draw-practice",
            DrawPad { strokes, revealed: is_checked, reference, guide: *guide.read() }
            div { class: "row draw-pad-actions",
                if is_checked {
                    button {
                        class: "primary",
                        onclick: move |_| {
                            strokes.write().clear();
                            checked.set(false);
                        },
                        "Again"
                    }
                } else {
                    button {
                        class: if *guide.read() { "outline active" } else { "outline" },
                        "aria-pressed": *guide.read(),
                        onclick: move |_| guide.toggle(),
                        "Show guide"
                    }
                    button { class: "primary", onclick: move |_| checked.set(true), "Check" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lone_point_draws_a_dot() {
        assert_eq!(svg_points(&[(1.0, 2.0)]), "1.0,2.0 1.0,2.0");
        assert_eq!(svg_points(&[(1.0, 2.0), (3.0, 4.5)]), "1.0,2.0 3.0,4.5");
    }

    #[test]
    fn reference_points_are_in_grid_units() {
        assert_eq!(
            grid_points(&vec![[58, 60], [217, 1]]),
            [(29.0, 30.0), (108.5, 0.5)]
        );
    }
}
