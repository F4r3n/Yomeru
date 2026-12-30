//! The pad a kanji writing card is drawn on. Strokes are kept in KanjiVG's
//! 109-unit grid, so they lie over the reference strokes ([`Stroke`]) shown
//! once the card is revealed, with the stroke order replayed and each drawn
//! stroke marked by the [`check`].

use dioxus::prelude::*;

use crate::icons::{Icon, IconName};
use kanjidic_types::Stroke;
pub(crate) use yomeru_core::stroke_check::Point;
use yomeru_core::stroke_check::{Issue, StrokeCheck, check, grid_points};

/// The pad's side in CSS pixels; `.draw-pad` in the theme matches it.
const PAD_PX: f64 = 280.0;
/// KanjiVG's grid, the pad's viewBox.
const GRID: f64 = 109.0;
/// Smallest move, in grid units, that adds a point.
const MIN_STEP: f64 = 0.8;
/// Seconds between two reference strokes in the replay.
const REPLAY_STEP: f64 = 0.6;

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

/// The check of `drawn` against `reference`; `None` with nothing drawn (the
/// kanji written on paper) or nothing to check against.
pub(crate) fn check_drawing(
    drawn: &[Vec<Point>],
    reference: Option<&[Stroke]>,
) -> Option<StrokeCheck> {
    let reference = reference.filter(|r| !r.is_empty())?;
    (!drawn.is_empty()).then(|| check(drawn, reference))
}

/// A drawn stroke's class once checked: right, a slip (order, direction) or
/// wrong.
fn stroke_class(issue: Option<Issue>) -> &'static str {
    match issue {
        None => "ok",
        Some(Issue::Order | Issue::Backwards) => "slip",
        Some(Issue::Shape | Issue::Extra) => "wrong",
    }
}

/// Draws `strokes` with mouse, pen or finger until `revealed`; then shows
/// them under `reference` (the kanji's strokes, if KanjiVG has it),
/// replaying its stroke order, each drawn stroke marked by `check`, the
/// missing ones in red, with the faults listed. With `guide`, the reference shows faintly under the
/// drawing all along, to trace. With `on_play`, a ▶ in the corner plays the
/// stroke order. The caller clears `strokes` for each card.
#[component]
pub(crate) fn DrawPad(
    strokes: Signal<Vec<Vec<Point>>>,
    revealed: bool,
    reference: Option<Vec<Stroke>>,
    #[props(default)] guide: bool,
    #[props(default)] check: Option<StrokeCheck>,
    /// Called when a revealed pad is touched: the caller starts a new try
    /// (clearing `strokes`), and the touch begins its first stroke. Without
    /// it a revealed pad can't be drawn on.
    #[props(default)]
    on_restart: Option<EventHandler<()>>,
    /// Called by the corner ▶, which the caller answers by revealing the
    /// pad; it then stands in for the Replay link.
    #[props(default)]
    on_play: Option<EventHandler<()>>,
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
            // The ▶ sits above the pad's corner, off the drawing area.
            div { class: "draw-pad-box",
                if let (Some(play), false) = (on_play, reference.is_empty()) {
                    button {
                        class: "draw-pad-play",
                        title: "Play the stroke order",
                        "aria-label": "Play the stroke order",
                        onclick: move |_| {
                            replay += 1;
                            play.call(());
                        },
                        Icon { name: IconName::Play, size: 16 }
                    }
                }
                div {
                    class,
                    onpointerdown: move |e| {
                        if revealed {
                            match on_restart {
                                Some(restart) => restart.call(()),
                                None => return,
                            }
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
                                        class: if check.as_ref().is_some_and(|c| c.missing.contains(&i)) { "missing" } else { "" },
                                        "pathLength": "1",
                                        style: "animation-delay: {i as f64 * REPLAY_STEP}s;",
                                        points: svg_points(s),
                                    }
                                }
                            }
                        }
                        g { class: "drawn",
                            for (i, s) in drawn.iter().enumerate() {
                                polyline {
                                    class: match (&check, revealed) {
                                        (Some(c), true) => stroke_class(c.drawn.get(i).and_then(|d| d.issue)),
                                        _ => "",
                                    },
                                    points: svg_points(s),
                                }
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
            }
            if let (Some(c), true) = (&check, revealed) {
                CheckResult { messages: c.messages() }
            }
            div { class: "row draw-pad-actions",
                if revealed {
                    if !reference.is_empty() && on_play.is_none() {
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

/// The checker's verdict under the pad: all right, or each fault.
#[component]
fn CheckResult(messages: Vec<String>) -> Element {
    rsx! {
        div { class: "check-result",
            if messages.is_empty() {
                div { class: "ok", "✓ Every stroke right" }
            } else {
                for m in messages {
                    div { class: "check-fault", "{m}" }
                }
            }
        }
    }
}

/// The buttons under a pad being drawn on: the faint guide to trace (when
/// there are strokes to show), shown pressed while `guide_on`, and Check.
#[component]
pub(crate) fn CheckControls(
    guide_on: bool,
    #[props(default = true)] can_guide: bool,
    on_guide: EventHandler<()>,
    on_check: EventHandler<()>,
) -> Element {
    rsx! {
        div { class: "row draw-pad-actions",
            if can_guide {
                button {
                    class: if guide_on { "outline active" } else { "outline" },
                    "aria-pressed": guide_on,
                    onclick: move |_| on_guide.call(()),
                    "Show guide"
                }
            }
            button { class: "primary", onclick: move |_| on_check.call(()), "Check" }
        }
    }
}

/// Practice outside review: draw `kanji`, then Check shows its strokes over
/// the drawing, marked, and Again clears it. Nothing is graded or scheduled.
/// `guide_on` is whether the guide starts shown.
#[component]
pub(crate) fn DrawPractice(kanji: char, guide_on: bool) -> Element {
    let mut strokes = use_signal(Vec::<Vec<Point>>::new);
    let mut checked = use_signal(|| false);
    // The stroke order shown by the ▶, nothing checked.
    let mut order = use_signal(|| false);
    let mut guide = use_signal(|| guide_on);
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
    let result = is_checked
        .then(|| check_drawing(&strokes.read(), reference.as_deref()))
        .flatten();
    rsx! {
        div { class: "draw-practice",
            DrawPad {
                strokes,
                revealed: is_checked || *order.read(),
                reference,
                guide: *guide.read(),
                check: result,
                on_restart: move |_| {
                    strokes.write().clear();
                    checked.set(false);
                    order.set(false);
                },
                on_play: move |_| order.set(true),
            }
            if is_checked {
                div { class: "row draw-pad-actions",
                    button {
                        class: "primary",
                        onclick: move |_| {
                            strokes.write().clear();
                            checked.set(false);
                            order.set(false);
                        },
                        "Again"
                    }
                }
            } else {
                // The stroke order shows as the guide pressed; pressing turns both off.
                CheckControls {
                    guide_on: guide() || order(),
                    on_guide: move |_| {
                        if order() {
                            order.set(false);
                            guide.set(false);
                        } else {
                            guide.toggle();
                        }
                    },
                    on_check: move |_| checked.set(true),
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
    fn nothing_drawn_is_not_checked() {
        let reference = vec![vec![[20, 20], [200, 20]]];
        assert!(check_drawing(&[], Some(&reference)).is_none());
        assert!(check_drawing(&[vec![(10.0, 10.0), (100.0, 10.0)]], None).is_none());
        assert!(check_drawing(&[vec![(10.0, 10.0), (100.0, 10.0)]], Some(&reference)).is_some());
    }
}
