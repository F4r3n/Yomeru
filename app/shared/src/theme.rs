//! Global CSS — the palettes of [`PALETTES`] (dark, or light via
//! `data-theme="light"` on <html>). Three-tier surface contrast: app bg
//! < rails/header (surface) < cards (card). Sidebar app-shell layout that
//! collapses to a top tab bar below 800px.

use dioxus::prelude::*;

// Self-hosted Noto Sans JP (japanese subset, from fontsource) so CJK glyphs
// render identically across OSes instead of falling through to whatever the
// browser's default CJK fallback is. unicode-range in `global_css` confines
// Noto to CJK; Latin text still resolves to Segoe UI / system-ui.
const NOTO_400: Asset = asset!("/assets/fonts/NotoSansJP-400.woff2");
const NOTO_500: Asset = asset!("/assets/fonts/NotoSansJP-500.woff2");
const NOTO_700: Asset = asset!("/assets/fonts/NotoSansJP-700.woff2");

const CJK_UNICODE_RANGE: &str = "U+3000-303F, U+3041-3096, U+309B-309F, U+30A0-30FF, \
    U+31F0-31FF, U+3220-3247, U+3280-32CB, U+FF01-FF5E, U+FF61-FF9F, U+FFE0-FFEE, \
    U+4E00-9FFF, U+3400-4DBF, U+F900-FAFF, U+FE30-FE4F";

pub fn global_css() -> String {
    let font_face = format!(
        r#"
@font-face {{
    font-family: 'Noto Sans JP';
    font-style: normal;
    font-weight: 400;
    font-display: swap;
    src: url("{r}") format("woff2");
    unicode-range: {range};
}}
@font-face {{
    font-family: 'Noto Sans JP';
    font-style: normal;
    font-weight: 500;
    font-display: swap;
    src: url("{m}") format("woff2");
    unicode-range: {range};
}}
@font-face {{
    font-family: 'Noto Sans JP';
    font-style: normal;
    font-weight: 700;
    font-display: swap;
    src: url("{b}") format("woff2");
    unicode-range: {range};
}}
"#,
        r = NOTO_400,
        m = NOTO_500,
        b = NOTO_700,
        range = CJK_UNICODE_RANGE,
    );
    format!("{font_face}{}{BASE_CSS}", palette_css())
}

/// Light or dark as shown, `data-theme` on `<html>`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Dark,
    Light,
}

impl Mode {
    pub fn id(self) -> &'static str {
        match self {
            Mode::Dark => "dark",
            Mode::Light => "light",
        }
    }
}

/// The mode setting: follow the system, or always dark or light.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeChoice {
    System,
    Dark,
    Light,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 3] = [Self::System, Self::Dark, Self::Light];

    /// Stored; never change one.
    pub fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    /// Anything but `"dark"` or `"light"` follows the system, the default.
    pub fn from_id(id: &str) -> ThemeChoice {
        match id {
            "dark" => Self::Dark,
            "light" => Self::Light,
            _ => Self::System,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }

    /// The mode to show when the system's is `system`.
    pub fn resolve(self, system: Mode) -> Mode {
        match self {
            Self::System => system,
            Self::Dark => Mode::Dark,
            Self::Light => Mode::Light,
        }
    }
}

/// The colours one palette gives one mode. Each field is the CSS variable of
/// the same name (`on_accent` → `--on-accent`).
#[derive(PartialEq)]
pub struct Colors {
    /// App background.
    pub bg: &'static str,
    /// Sidebar, top bar; the page popup's background.
    pub surface: &'static str,
    /// Cards, inputs.
    pub card: &'static str,
    pub border: &'static str,
    pub text: &'static str,
    pub subtext: &'static str,
    pub accent: &'static str,
    /// Text on an `accent` background.
    pub on_accent: &'static str,
    pub green: &'static str,
    pub red: &'static str,
    pub yellow: &'static str,
    pub blue: &'static str,
}

impl Colors {
    /// `--bg:#…;--surface:#…;…`, the declarations of a rule.
    pub fn css_vars(&self) -> String {
        [
            ("bg", self.bg),
            ("surface", self.surface),
            ("card", self.card),
            ("border", self.border),
            ("text", self.text),
            ("subtext", self.subtext),
            ("accent", self.accent),
            ("on-accent", self.on_accent),
            ("green", self.green),
            ("red", self.red),
            ("yellow", self.yellow),
            ("blue", self.blue),
        ]
        .iter()
        .map(|(name, value)| format!("--{name}:{value};"))
        .collect()
    }
}

/// A colour theme, chosen in Settings › Appearance, `data-palette` on
/// `<html>`. Each has a dark and a light version.
#[derive(PartialEq)]
pub struct Palette {
    /// Stored and put in `data-palette`; never change one.
    pub id: &'static str,
    pub name: &'static str,
    pub dark: Colors,
    pub light: Colors,
}

impl Palette {
    pub fn colors(&self, mode: Mode) -> &Colors {
        match mode {
            Mode::Dark => &self.dark,
            Mode::Light => &self.light,
        }
    }

    /// The palette stored under `id`, or the default for an unknown one.
    pub fn by_id(id: &str) -> &'static Palette {
        PALETTES
            .iter()
            .find(|p| p.id == id)
            .unwrap_or(DEFAULT_PALETTE)
    }
}

/// The palette until one is chosen, and for an unknown id.
pub const DEFAULT_PALETTE: &Palette = &SUMI;

const SUMI: Palette = Palette {
    id: "sumi",
    name: "Sumi",
    // Warm charcoal ink, a vermilion seal for the accent.
    dark: Colors {
        bg: "#141312",
        surface: "#1b1a18",
        card: "#262422",
        border: "#3a3734",
        text: "#ebe6dd",
        subtext: "#a8a196",
        accent: "#ec6f4c",
        on_accent: "#141312",
        green: "#8fbf7a",
        red: "#e5685f",
        yellow: "#e2b45a",
        blue: "#7fa8c9",
    },
    // Paper.
    light: Colors {
        bg: "#f4f1ea",
        surface: "#ebe6dc",
        card: "#fbf9f4",
        border: "#d3ccbf",
        text: "#2b2723",
        subtext: "#6b645a",
        accent: "#c2412a",
        on_accent: "#ffffff",
        green: "#4f7a3a",
        red: "#b3261e",
        yellow: "#9a6a00",
        blue: "#2f6690",
    },
};

/// Every palette, the default first. `app/web/index.html` repeats each one's
/// `bg` and `text` for its loading screen.
pub const PALETTES: &[Palette] = &[
    SUMI,
    Palette {
        id: "catppuccin",
        name: "Catppuccin",
        // Mocha
        dark: Colors {
            bg: "#181825",      // crust
            surface: "#1e1e2e", // base
            card: "#313244",    // surface0
            border: "#45475a",
            text: "#cdd6f4",
            subtext: "#a6adc8",
            accent: "#cba6f7",
            on_accent: "#1e1e2e",
            green: "#a6e3a1",
            red: "#f38ba8",
            yellow: "#f9e2af",
            blue: "#89dceb",
        },
        // Latte
        light: Colors {
            bg: "#eff1f5",      // base
            surface: "#e6e9ef", // mantle
            card: "#ffffff",
            border: "#bcc0cc",
            text: "#4c4f69",
            subtext: "#6c6f85",
            accent: "#8839ef",
            on_accent: "#ffffff",
            green: "#40a02b",
            red: "#d20f39",
            yellow: "#df8e1d",
            blue: "#04a5e5",
        },
    },
    Palette {
        id: "zinc",
        name: "Zinc",
        // Neutral grey, no tint; teal accent.
        dark: Colors {
            bg: "#111113",
            surface: "#18181b",
            card: "#232326",
            border: "#3a3a40",
            text: "#e4e4e7",
            subtext: "#a1a1aa",
            accent: "#2dd4bf",
            on_accent: "#0b1514",
            green: "#4ade80",
            red: "#f87171",
            yellow: "#fbbf24",
            blue: "#60a5fa",
        },
        light: Colors {
            bg: "#f4f4f5",
            surface: "#e9e9ec",
            card: "#ffffff",
            border: "#d4d4d8",
            text: "#27272a",
            subtext: "#52525b",
            accent: "#0f766e",
            on_accent: "#ffffff",
            green: "#15803d",
            red: "#dc2626",
            yellow: "#b45309",
            blue: "#2563eb",
        },
    },
    Palette {
        id: "graphite",
        name: "Graphite",
        // Near-neutral graphite; indigo (ai-iro) accent.
        dark: Colors {
            bg: "#101114",
            surface: "#16181c",
            card: "#212328",
            border: "#363a42",
            text: "#e3e6eb",
            subtext: "#9ca3ae",
            accent: "#79a7dc",
            on_accent: "#0e1116",
            green: "#86c58a",
            red: "#ec7a72",
            yellow: "#e5be62",
            blue: "#9cc4f0",
        },
        light: Colors {
            bg: "#f2f4f7",
            surface: "#e7eaef",
            card: "#ffffff",
            border: "#cdd2da",
            text: "#1f2430",
            subtext: "#586172",
            accent: "#2f5d9a",
            on_accent: "#ffffff",
            green: "#2f7d45",
            red: "#c0392b",
            yellow: "#a66a00",
            blue: "#2a6fc9",
        },
    },
];

/// One rule per palette and mode. Until `data-palette` is set, `:root` gets
/// the default palette (its light colours under `data-theme="light"`); a
/// `data-palette` with no `data-theme` is dark.
fn palette_css() -> String {
    let default = DEFAULT_PALETTE;
    let mut css = format!(
        ":root{{{}}}\n:root[data-theme=\"light\"]{{{}}}\n",
        default.dark.css_vars(),
        default.light.css_vars(),
    );
    for p in PALETTES {
        css += &format!(
            ":root[data-palette=\"{id}\"]{{{dark}}}\n\
             :root[data-palette=\"{id}\"][data-theme=\"light\"]{{{light}}}\n",
            id = p.id,
            dark = p.dark.css_vars(),
            light = p.light.css_vars(),
        );
    }
    css
}

const BASE_CSS: &str = r#"
* { box-sizing: border-box; margin: 0; padding: 0; -webkit-tap-highlight-color: transparent; }
html, body { height: 100%; }
/* The browser's own controls (scrollbars, dropdown lists, checkboxes). */
:root { color-scheme: dark; }
:root[data-theme="light"] { color-scheme: light; }
html { -webkit-text-size-adjust: 100%; }
body {
    background: var(--bg);
    color: var(--text);
    font-family: "Noto Sans JP", "Segoe UI", system-ui, sans-serif;
    font-size: 14px;
    line-height: 1.5;
    -webkit-font-smoothing: antialiased;
    overscroll-behavior-y: contain;
}
button, a, input, select, textarea { touch-action: manipulation; }

/* ── Layout shell ─────────────────────────────────────────────────── */
.app-shell {
    min-height: 100vh;
    display: grid;
    grid-template-rows: 56px 1fr;
    grid-template-columns: 220px 1fr;
    grid-template-areas:
        "topbar  topbar"
        "sidebar main";
}
.topbar {
    grid-area: topbar;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 20px;
    position: sticky;
    top: 0;
    z-index: 10;
}
.brand {
    display: flex;
    align-items: baseline;
    gap: 10px;
    color: var(--text);
    text-decoration: none;
}
.brand .mark { font-size: 22px; color: var(--accent); }
.brand .name { font-size: 17px; font-weight: 700; letter-spacing: 0.3px; }
.brand .tag  { font-size: 12px; color: var(--subtext); }

.topbar-actions { display: flex; align-items: center; gap: 8px; }
.icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: transparent;
    color: var(--subtext);
    border: 1px solid transparent;
    border-radius: 6px;
    padding: 6px 10px;
    font-size: 14px;
    cursor: pointer;
}
.icon-btn:hover { color: var(--text); background: var(--card); }
.icon-btn.lookups-on { color: var(--accent); }
.icon-btn.sync-warning, .icon-btn.sync-warning:hover { color: var(--yellow); }
.icon-btn.sync-spinner { cursor: default; color: var(--subtext); }

.sidebar {
    grid-area: sidebar;
    background: var(--surface);
    border-right: 1px solid var(--border);
    padding: 16px 10px;
    display: flex;
    flex-direction: column;
    gap: 2px;
}
.sidebar .nav-tab {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 12px;
    border-radius: 6px;
    color: var(--subtext);
    text-decoration: none;
    font-size: 13px;
    font-weight: 500;
    border-left: 2px solid transparent;
    transition: background 0.12s, color 0.12s, border-color 0.12s;
}
.sidebar .nav-tab:hover { color: var(--text); background: var(--card); }
.sidebar .nav-tab.active,
.sidebar .nav-tab.active:hover {
    color: var(--on-accent);
    background: var(--accent);
    border-left-color: var(--accent);
}
.sidebar .nav-tab.active .nav-icon { opacity: 1; }
.sidebar .nav-tab .nav-icon { width: 18px; display: inline-flex; justify-content: center; opacity: 0.85; }
.sidebar .nav-glyph { font-size: 15px; line-height: 1; font-weight: 400; }
.sidebar .nav-count {
    margin-left: auto;
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--accent);
    color: var(--on-accent);
    font-size: 11px;
    font-weight: 600;
    line-height: 1.5;
}
.sidebar .nav-tab.active .nav-count { background: var(--on-accent); color: var(--accent); }
.sidebar .nav-section {
    margin: 14px 12px 4px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.6px;
    text-transform: uppercase;
    color: var(--subtext);
    opacity: 0.8;
}
.sidebar .nav-section:empty { margin: 8px 12px; border-top: 1px solid var(--border); }

.content {
    grid-area: main;
    padding: 28px 32px 48px;
    overflow-x: hidden;
    /* Without this, a `clip`ped .content can't shrink below its widest
       unbreakable child (a long trouble-word gloss), so the grid column
       grows past the screen and the page scrolls sideways. */
    min-width: 0;
}
/* `clip` cuts the same overflow without making .content a scroll box, so
   `position: sticky` inside it follows the page scroll (kanji finder). */
@supports (overflow: clip) { .content { overflow-x: clip; } }
.content-inner { max-width: 880px; }

/* ── Responsive: collapse to top tab bar on narrow screens ────────── */
@media (max-width: 800px) {
    .app-shell {
        grid-template-rows: 56px auto 1fr;
        grid-template-columns: 1fr;
        grid-template-areas:
            "topbar"
            "sidebar"
            "main";
    }
    .sidebar {
        flex-direction: row;
        flex-wrap: nowrap;
        overflow-x: auto;
        scrollbar-width: none;
        border-right: none;
        border-bottom: 1px solid var(--border);
        padding: 6px 10px;
        gap: 2px;
    }
    .sidebar::-webkit-scrollbar { display: none; }
    .sidebar .nav-tab {
        border-left: none;
        border-bottom: 2px solid transparent;
        border-radius: 4px;
        padding: 10px 12px;
        white-space: nowrap;
        flex-shrink: 0;
    }
    .sidebar .nav-tab .nav-icon { display: none; }
    .sidebar .nav-section { display: none; }
    .sidebar .nav-tab.active { border-left: none; }
    .content { padding: 16px 14px 32px; }
    .content-inner { max-width: 100%; }
    .brand .tag { display: none; }
    .topbar { padding: 0 14px; }
}

/* ── Phone breakpoint: bigger touch targets, single-column forms ──── */
@media (max-width: 540px) {
    body { font-size: 15px; }
    button {
        padding: 10px 14px;
        font-size: 14px;
        min-height: 40px;
    }
    .icon-btn { min-height: 40px; min-width: 40px; padding: 8px 10px; }
    input, select, textarea {
        font-size: 16px;   /* iOS/Chrome: prevent zoom-on-focus */
        padding: 10px 12px;
        min-height: 44px;
    }
    .page-header {
        flex-direction: column;
        align-items: flex-start;
        gap: 8px;
    }
    .page-header h2 { font-size: 20px; }
    /* All stat cards on one row: three in a two-column wrap left one
       stranded on its own line. */
    .content .stat-grid { grid-auto-flow: column; grid-auto-columns: minmax(0, 1fr); grid-template-columns: none; gap: 8px; }
    .stat-card { padding: 10px 12px; min-width: 0; }
    .stat-card .stat-value { font-size: 22px; }
    .stat-card .stat-label { font-size: 10px; letter-spacing: 0.04em; }
    .card { padding: 14px 14px; border-radius: 8px; }
    .review-card { padding: 14px 14px; }
    .review-card .face { padding: 24px 8px; }
    .review-card .face .word { font-size: 30px; }
    .rate-grid { gap: 6px; }
    .rate-grid button { padding: 14px 4px; font-size: 13px; }
    .hero-search input[type="search"] {
        padding: 12px 14px;
    }
    .empty-state { padding: 40px 12px; }
    .empty-state .glyph { font-size: 36px; }
    .headword { font-size: 21px; }
    .toolbar { gap: 8px; }
    .toolbar .count { width: 100%; }
}

/* ── Staged tabs: staged cards ────────────────────────────────────── */
.staged-item {
    display: grid;
    grid-template-columns: 1fr auto;
    grid-template-areas: "head actions" "detail detail";
    align-items: center;
    column-gap: 12px;
    cursor: pointer;
}
.si-head { grid-area: head; display: flex; flex-wrap: wrap; align-items: baseline; gap: 8px; min-width: 0; }
.si-actions { grid-area: actions; display: flex; gap: 8px; }
.staged-item .entry-detail { grid-area: detail; min-width: 0; cursor: auto; }

/* Small screens: Accept/Reject only on the tapped word, under its meaning. */
@media (max-width: 700px) {
    .staged-item { grid-template-columns: 1fr; grid-template-areas: "head" "detail" "actions"; }
    .si-actions { display: none; padding-top: 10px; }
    .staged-item.open .si-actions { display: flex; }
    .si-actions button { flex: 1; min-height: 40px; }
}

/* ── Word list: one row per word, its directions side by side ─────── */
.card.word-list { padding: 0; }
.word-item {
    display: grid;
    /* Fixed middle column so directions line up from row to row. */
    grid-template-columns: minmax(120px, 1fr) 270px auto;
    align-items: center;
    gap: 6px 16px;
    padding: 10px 16px;
    border-bottom: 1px solid var(--border);
}
.word-item:last-child { border-bottom: none; }
.wi-word { display: flex; align-items: baseline; gap: 8px; min-width: 0; }
.wi-head { font-size: 16px; color: var(--text); }
.wi-reading { font-size: 12px; color: var(--subtext); }
.wi-dirs { display: flex; flex-direction: column; gap: 4px; }
.wi-dir { display: grid; grid-template-columns: 84px 1fr auto; align-items: center; gap: 8px; font-size: 12px; }
.wi-dir-name { color: var(--subtext); }
.wi-state { color: var(--subtext); opacity: 0.8; }
.wi-actions { display: flex; gap: 6px; justify-content: flex-end; }

/* ── Kanji list: a row per kanji, opening to its details ──────────── */
.kanji-item { border-bottom: 1px solid var(--border); }
.kanji-item:last-child { border-bottom: none; }
.kanji-item.open { background: var(--card); }
.ki-row {
    display: grid;
    grid-template-columns: auto 1fr auto 72px;
    align-items: center;
    gap: 12px;
    padding: 8px 16px;
    cursor: pointer;
}
.ki-kanji { font-size: 28px; line-height: 1.2; color: var(--text); }
.ki-info { display: flex; flex-direction: column; min-width: 0; }
.ki-gloss { font-size: 14px; color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ki-reading { font-size: 12px; color: var(--subtext); }
.ki-row .badge { justify-self: end; }
.ki-row .wi-state { font-size: 12px; }
.ki-detail { padding: 4px 16px 14px; display: flex; flex-direction: column; gap: 12px; }
.ki-actions { display: flex; justify-content: flex-end; }

.empty-state .glyph-kanji { font-size: 40px; line-height: 1; }

/* ── Kanji coverage: a level's kanji as a grid ────────────────────── */
.coverage { display: flex; flex-direction: column; gap: 14px; }
.band-picker { container-type: inline-size; }
.band-bar { display: flex; gap: 3px; }
.band-cell {
    flex: 1; min-width: 0; padding: 0; border: none; background: none; cursor: pointer;
    display: flex; flex-direction: column; align-items: center; gap: 4px;
}
.band-track.coverage-bar { width: 100%; height: 14px; }
.band-tick { font-size: 11px; color: var(--subtext); }
.band-cell:hover .band-tick { color: var(--text); }
.band-cell.active .band-track.coverage-bar { border-color: var(--accent); box-shadow: 0 0 0 1px var(--accent); }
.band-cell.active .band-tick { color: var(--accent); font-weight: 600; }
@container (max-width: 360px) {
    .band-track.coverage-bar { height: 22px; }
    .band-cell:not(.active) .band-tick { visibility: hidden; }
    .band-cell.active .band-tick { white-space: nowrap; }
}
.coverage-summary { display: flex; flex-direction: column; gap: 6px; font-size: 13px; }
.coverage-title { font-weight: 600; font-size: 14px; }
.coverage-bar { display: flex; height: 8px; border-radius: 4px; overflow: hidden; background: var(--card); border: 1px solid var(--border); }
.coverage-bar .mature { background: var(--green); }
.coverage-bar .young { background: color-mix(in srgb, var(--green) 45%, transparent); }
.coverage-bar .learning { background: var(--yellow); }
.coverage-legend { display: flex; flex-wrap: wrap; gap: 4px 14px; }
.coverage-legend span { display: inline-flex; align-items: center; gap: 6px; }
.coverage-legend .dot { width: 9px; height: 9px; border-radius: 50%; border: 1px solid var(--border); }
.coverage-legend .dot.mature { background: var(--green); border-color: var(--green); }
.coverage-legend .dot.young { background: color-mix(in srgb, var(--green) 45%, transparent); border-color: var(--green); }
.coverage-legend .dot.learning { background: var(--yellow); border-color: var(--yellow); }
.coverage-grid {
    display: grid; grid-template-columns: repeat(auto-fill, minmax(44px, 1fr)); gap: 6px;
    grid-auto-flow: row dense;
}
.coverage-grid .after { order: 2; }
.cov-tile {
    aspect-ratio: 1;
    font-size: 22px;
    font-weight: 400;
    padding: 0;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: transparent;
    color: var(--subtext);
    opacity: 0.55;
    cursor: pointer;
}
.cov-tile:hover { opacity: 1; color: var(--text); }
.cov-tile.learning { opacity: 1; color: var(--text); border-color: var(--yellow); }
.cov-tile.young { opacity: 1; color: var(--text); border-color: var(--green); }
.cov-tile.mature { opacity: 1; color: var(--text); border-color: var(--green); background: color-mix(in srgb, var(--green) 22%, transparent); }
.cov-tile.selected { outline: 2px solid var(--accent); outline-offset: 1px; opacity: 1; }
.coverage-detail {
    display: flex; flex-direction: column; gap: 10px;
    grid-column: 1 / -1; order: 1; scroll-margin: 56px 0 12px;
}
.coverage-detail-head { display: flex; align-items: center; gap: 12px; }
.coverage-detail-head .kanji-deck { margin-left: auto; }
.badge.mature { background: var(--green); color: var(--on-accent); }
.badge.young { background: color-mix(in srgb, var(--green) 35%, transparent); }
.badge.learning { background: var(--yellow); color: var(--on-accent); }

/* Phone: word on top, directions below; Reset/Delete only for the row
   that was tapped, so a stray tap can't hit Delete. */
@media (max-width: 700px) {
    .word-item { grid-template-columns: 1fr; padding: 10px 14px; cursor: pointer; }
    .wi-actions { display: none; padding-top: 4px; }
    .word-item.open { background: var(--card); }
    .word-item.open .wi-actions { display: flex; }
    .wi-actions button { flex: 1 1 auto; min-height: 40px; padding-inline: 10px; white-space: nowrap; }
}


/* ── Privacy policy ───────────────────────────────────────────────── */
.privacy h4 { font-size: 15px; margin: 22px 0 6px; color: var(--text); }
.privacy p, .privacy li { font-size: 14px; line-height: 1.6; }
.privacy p { margin: 0 0 8px; }
.privacy ul { margin: 0 0 8px; padding-left: 20px; }
.privacy li { margin-bottom: 4px; }
.privacy code { font-size: 13px; overflow-wrap: anywhere; }

/* ── Safe areas (notches, gesture bars) ───────────────────────────── */
@supports (padding: max(0px)) {
    .topbar  { padding-left:  max(20px, env(safe-area-inset-left));
               padding-right: max(20px, env(safe-area-inset-right)); }
    .content { padding-left:  max(14px, env(safe-area-inset-left));
               padding-right: max(14px, env(safe-area-inset-right));
               padding-bottom: max(32px, env(safe-area-inset-bottom)); }
}

/* ── Icons ───────────────────────────────────────────────────────── */
.icon { display: block; flex-shrink: 0; }
/* Large glyphs read heavy at the default stroke; thin them out. */
.empty-state .glyph .icon { stroke-width: 1.5; }
.spin { display: inline-flex; animation: spin 1s linear infinite; }
@keyframes spin { to { transform: rotate(360deg); } }
@media (prefers-reduced-motion: reduce) { .spin { animation: none; } }

/* ── Inputs & buttons ─────────────────────────────────────────────── */
button {
    border: none;
    border-radius: 6px;
    cursor: pointer;
    font-size: 13px;
    font-weight: 500;
    padding: 7px 14px;
    background: var(--card);
    color: var(--text);
    transition: opacity 0.15s, background 0.15s, transform 0.04s;
}
button:hover:not(:disabled) { opacity: 0.88; }
button:active:not(:disabled) { transform: translateY(1px); }
button:disabled { opacity: 0.4; cursor: not-allowed; }
button.primary { background: var(--accent); color: var(--on-accent); }
button.danger  { background: var(--red);    color: var(--on-accent); }
button.success { background: var(--green);  color: var(--on-accent); }
button.warning { background: var(--yellow); color: var(--on-accent); }
/* Secondary call to action: visible on a card without competing with the
   filled .primary button on the same screen. */
button.outline {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    background: transparent;
    color: var(--accent);
    box-shadow: inset 0 0 0 1px var(--accent);
}
button.link {
    background: transparent;
    color: var(--accent);
    padding: 4px 8px;
}
button.link:hover:not(:disabled) { text-decoration: underline; }
button.outline:hover:not(:disabled) { background: var(--accent); color: var(--on-accent); opacity: 1; }
/* Undo on review cards: a bare grey glyph, there when needed but not
   competing with the card. */
button.undo {
    background: transparent;
    color: var(--subtext);
    padding: 2px 6px;
    font-size: 16px;
    line-height: 1;
}
button.undo:hover:not(:disabled) { color: var(--accent); opacity: 1; }

input[type="range"] { accent-color: var(--accent); }

input, select, textarea {
    background: var(--card);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 8px 12px;
    font-size: 14px;
    font-family: inherit;
    width: 100%;
}
input:focus, select:focus, textarea:focus {
    outline: none;
    border-color: var(--accent);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 25%, transparent);
}

/* ── Cards & typography ───────────────────────────────────────────── */
.card {
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 16px 18px;
    margin-bottom: 12px;
}

.row { display: flex; gap: 8px; align-items: center; }
.col { display: flex; flex-direction: column; gap: 8px; }
.muted { color: var(--subtext); }
.error { color: var(--red); }
.ok    { color: var(--green); }

.headword { font-size: 24px; font-weight: 600; color: var(--text); letter-spacing: 0.2px; }
.kanji-sub { color: var(--subtext); font-size: 16px; font-weight: 500; }
.freq-badge { font-size: 10px; color: var(--subtext); border: 1px solid var(--border);
              border-radius: 999px; padding: 1px 7px; font-weight: 500; align-self: center; white-space: nowrap; }
.reading  { color: var(--subtext); font-size: 14px; margin-top: 2px; }
.pos      { color: var(--yellow);  font-size: 12px; margin-top: 6px; font-style: italic; }
.gloss    { color: var(--text);    font-size: 13px; margin-top: 2px; }

table { width: 100%; border-collapse: collapse; }
th, td { padding: 9px 8px; text-align: left; border-bottom: 1px solid var(--border); font-size: 13px; }
th { color: var(--subtext); font-weight: 500; }

.badge {
    display: inline-block;
    padding: 2px 8px;
    border-radius: 10px;
    font-size: 11px;
    font-weight: 500;
    background: var(--border);
    color: var(--text);
}
.badge.staging { background: var(--yellow); color: var(--on-accent); }
.badge.active  { background: var(--green);  color: var(--on-accent); }
.badge.due     { background: var(--red);    color: var(--on-accent); }
.badge.new     { background: var(--blue);   color: var(--on-accent); }
.badge.fail    { background: var(--red);    color: var(--on-accent); }

/* ── Word rows (trouble words, session recap) ────────────────────── */
.word-rows { display: flex; flex-direction: column; }
.word-row {
    display: flex;
    align-items: baseline;
    gap: 10px;
    padding: 8px 0;
    border-top: 1px solid var(--border);
    min-width: 0;
}
.word-row:first-child { border-top: none; }
.word-row .w { font-size: 18px; font-weight: 600; white-space: nowrap; }
.word-row .r { color: var(--subtext); font-size: 13px; white-space: nowrap; }
.word-row .g {
    color: var(--subtext);
    font-size: 13px;
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
}
.word-row .n { color: var(--subtext); font-size: 11px; white-space: nowrap; flex-shrink: 0; }
.word-row .badge { flex-shrink: 0; }
details.info { margin-bottom: 8px; font-size: 12px; color: var(--subtext); }
details.info summary {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    width: fit-content;
    list-style: none;
    user-select: none;
}
details.info summary::-webkit-details-marker { display: none; }
details.info summary:hover { color: var(--text); }
details.info ul { margin: 6px 0 4px 18px; display: flex; flex-direction: column; gap: 2px; }
.recap-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
    gap: 12px;
    margin-top: 16px;
}
.recap-grid .card { margin-bottom: 0; }

.loading { color: var(--subtext); padding: 32px; text-align: center; }
.empty   { color: var(--subtext); padding: 32px; text-align: center; }

/* ── Page header ─────────────────────────────────────────────────── */
.page-header {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 14px;
}
.page-header h2 {
    font-size: 22px;
    font-weight: 700;
    color: var(--text);
    letter-spacing: 0.2px;
}
.page-header .subtitle { color: var(--subtext); font-size: 13px; margin-top: 2px; }
.page-header .actions { display: flex; gap: 8px; align-items: center; }

.section-title {
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--subtext);
    margin-bottom: 8px;
}

/* ── Stats / chips / toolbar ─────────────────────────────────────── */
.stat-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
    gap: 12px;
    margin-bottom: 16px;
}
.stat-card {
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 14px 16px;
}
.stat-card .stat-value {
    font-size: 26px;
    font-weight: 700;
    color: var(--text);
    line-height: 1.1;
}
.stat-card .stat-label {
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--subtext);
    margin-top: 4px;
}
.stat-card.accent .stat-value { color: var(--accent); }
.stat-card .stat-sub { font-size: 11px; color: var(--subtext); margin-top: 2px; white-space: nowrap; }
.stats-progress { display: flex; flex-direction: column; gap: 14px; margin-top: 20px; }
.stats-progress .section-title { margin-bottom: 0; }
.stats-progress-row { display: flex; flex-direction: column; gap: 6px; }
.stats-progress-row .link { align-self: flex-start; padding-left: 0; font-size: 13px; }
.stat-card.warn   .stat-value { color: var(--yellow); }
.stat-card.danger .stat-value { color: var(--red); }

/* ── Forecast chart ──────────────────────────────────────────────── */
.forecast {
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 16px;
    margin-bottom: 16px;
}
.forecast-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    margin-bottom: 14px;
}
.forecast-head .section-title { margin-bottom: 0; }
.forecast-tabs, .seg-tabs { display: flex; flex-wrap: wrap; gap: 4px; }
.forecast-tabs button, .seg-tabs button {
    font-size: 12px;
    font-weight: 500;
    padding: 4px 11px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: transparent;
    color: var(--subtext);
    cursor: pointer;
}
.forecast-tabs button:hover, .seg-tabs button:hover { color: var(--text); }
.forecast-tabs button.active, .seg-tabs button.active {
    background: var(--accent);
    color: var(--on-accent);
    border-color: var(--accent);
}
.forecast-chart {
    display: flex;
    align-items: flex-end;
    gap: 3px;
    height: 130px;
}
.forecast-bar-wrap {
    position: relative;
    flex: 1;
    height: 100%;
    display: flex;
    align-items: flex-end;
}
.forecast-bar {
    width: 100%;
    background: var(--accent);
    border-radius: 3px 3px 0 0;
    min-height: 2px;
    transition: height 0.15s ease, background 0.15s ease;
}
.forecast-bar-wrap:hover .forecast-bar { background: var(--text); }
.forecast-tip {
    position: absolute;
    bottom: calc(100% + 6px);
    left: 50%;
    transform: translateX(-50%);
    background: var(--text);
    color: var(--card);
    padding: 5px 9px;
    border-radius: 6px;
    font-size: 12px;
    line-height: 1.3;
    white-space: nowrap;
    text-align: center;
    pointer-events: none;
    opacity: 0;
    transition: opacity 0.12s ease;
    z-index: 5;
}
.forecast-tip strong { font-weight: 700; }
.forecast-tip .tip-span {
    display: block;
    font-size: 10px;
    opacity: 0.7;
}
.forecast-tip::after {
    content: "";
    position: absolute;
    top: 100%;
    left: 50%;
    transform: translateX(-50%);
    border: 4px solid transparent;
    border-top-color: var(--text);
}
.forecast-bar-wrap:hover .forecast-tip { opacity: 1; }
.forecast-axis { display: flex; gap: 3px; margin-top: 6px; }
.forecast-axis .tick {
    flex: 1;
    text-align: center;
    font-size: 10px;
    color: var(--subtext);
    white-space: nowrap;
    overflow: visible;
}
.forecast-total { margin-top: 12px; font-size: 13px; color: var(--subtext); }
.forecast-total strong { color: var(--text); }

/* ── Review heatmap ──────────────────────────────────────────────── */
.heatmap {
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 16px;
    margin-bottom: 16px;
}
.heatmap-streaks {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 18px;
    margin-bottom: 12px;
    font-size: 13px;
    color: var(--subtext);
}
.heatmap-streak-value { font-size: 18px; font-weight: 700; color: var(--text); }
/* rtl so a narrow screen opens scrolled to the right end: today. */
.heatmap-scroll { overflow-x: auto; direction: rtl; padding-bottom: 4px; }
.heatmap-grid {
    direction: ltr;
    display: inline-grid;
    grid-template-columns: auto repeat(53, 11px);
    grid-template-rows: auto repeat(7, 11px);
    gap: 3px;
}
.heatmap-month, .heatmap-weekday {
    font-size: 10px;
    line-height: 1;
    color: var(--subtext);
    white-space: nowrap;
}
.heatmap-month { padding-bottom: 3px; }
.heatmap-weekday { padding-right: 4px; align-self: center; }
.heatmap-cell {
    width: 11px;
    height: 11px;
    border-radius: 2px;
    background: color-mix(in srgb, var(--border) 55%, var(--card));
    cursor: pointer;
}
.heatmap-cell[data-level="1"] { background: color-mix(in srgb, var(--accent) 30%, var(--card)); }
.heatmap-cell[data-level="2"] { background: color-mix(in srgb, var(--accent) 55%, var(--card)); }
.heatmap-cell[data-level="3"] { background: color-mix(in srgb, var(--accent) 80%, var(--card)); }
.heatmap-cell[data-level="4"] { background: var(--accent); }
.heatmap-cell:hover, .heatmap-cell.picked { outline: 1px solid var(--text); outline-offset: 1px; }
.heatmap-foot {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
}
.heatmap-legend {
    display: flex;
    align-items: center;
    gap: 3px;
    margin-top: 12px;
    font-size: 10px;
    color: var(--subtext);
}
.heatmap-legend .heatmap-cell { cursor: default; }
.heatmap-legend .heatmap-cell:hover { outline: none; }
.heatmap-note { margin-top: 8px; font-size: 12px; color: var(--yellow); }

.chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 999px;
    padding: 4px 12px;
    font-size: 13px;
    color: var(--text);
    cursor: pointer;
    transition: background 0.12s, border-color 0.12s, color 0.12s;
}
.chip:hover { border-color: var(--accent); color: var(--accent); }
.chip-list { display: flex; flex-wrap: wrap; gap: 6px; }

/* ── Page tabs (Lookup modes, Words, Kanji views) + kanji finder ─── */
.page-tabs { display: flex; flex-wrap: wrap; gap: 4px; }
.lookup-modes, .page-tabs { margin-bottom: 12px; }
.lookup-modes a, .page-tabs a, .page-tabs button {
    font-size: 13px;
    font-weight: 500;
    padding: 5px 12px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: transparent;
    color: var(--subtext);
    text-decoration: none;
    cursor: pointer;
}
.lookup-modes a:hover, .page-tabs a:hover, .page-tabs button:hover { color: var(--text); }
.lookup-modes a.active, .page-tabs a.active, .page-tabs button.active { background: var(--accent); color: var(--on-accent); border-color: var(--accent); }
/* ── Sentence tab ────────────────────────────────────────────────── */
.sentence-input {
    width: 100%;
    box-sizing: border-box;
    resize: vertical;
    font-size: 18px;
    line-height: 1.5;
}
.sentence-text {
    font-size: 22px;
    line-height: 2.1;
    margin-bottom: 14px;
    overflow-wrap: anywhere;
}
/* Each word underlined, a hair apart so neighbours read as two. */
.sentence-word {
    cursor: pointer;
    margin: 0 1px;
    border-radius: 4px;
    text-decoration: underline;
    text-decoration-color: var(--accent);
    text-decoration-thickness: 2px;
    text-underline-offset: 6px;
    -webkit-box-decoration-break: clone;
    box-decoration-break: clone;
}
.sentence-word:hover { background: color-mix(in srgb, var(--accent) 12%, transparent); }
.sentence-word.point { text-decoration-color: var(--blue); }
.sentence-word.unknown { text-decoration-style: dotted; text-decoration-color: var(--subtext); cursor: default; }
.sentence-word.marked { background: color-mix(in srgb, var(--accent) 22%, transparent); }
.sentence-word.open { background: var(--accent); color: var(--on-accent); text-decoration-color: var(--on-accent); }
/* An expression's words (気に入る), together on a tint. */
.sentence-phrase {
    cursor: pointer;
    padding: 5px 3px 9px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--yellow) 16%, transparent);
    -webkit-box-decoration-break: clone;
    box-decoration-break: clone;
}
.sentence-phrase.open { background: color-mix(in srgb, var(--yellow) 34%, transparent); }
/* The expression the open word is in, above its card. */
.sentence-in-phrase { display: flex; margin: -4px 0 14px; }
.sentence-word-point.phrase { border-color: var(--yellow); }
.sentence-word-point.phrase:hover { background: color-mix(in srgb, var(--yellow) 15%, transparent); }
.sentence-entry { margin: -6px 0 14px; }
.sentence-entry-actions { gap: 6px; justify-content: flex-end; margin-top: 6px; }
.sentence-form { font-size: 15px; margin-bottom: 6px; }
.sentence-how { margin-left: 8px; font-size: 12px; color: var(--accent); }
/* The grammar inside the open word (the passive of 活かされる). */
.sentence-word-points { display: flex; flex-wrap: wrap; gap: 6px; margin-bottom: 8px; }
.sentence-word-point {
    display: flex;
    align-items: baseline;
    gap: 6px;
    padding: 3px 10px;
    border-radius: 999px;
    border: 1px solid var(--blue);
    background: var(--card);
    color: var(--text);
    cursor: pointer;
}
.sentence-word-point:hover { background: color-mix(in srgb, var(--blue) 15%, transparent); }
.sentence-word-point .pattern { font-size: 14px; }
.sentence-word-point .meaning { font-size: 12px; color: var(--subtext); }
.sentence-grammar { margin-bottom: 6px; scroll-margin: 12px; }
.sentence-grammar-row {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    text-align: left;
    padding: 8px 10px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--card);
    color: var(--text);
    cursor: pointer;
}
.sentence-grammar-row:hover { border-color: var(--accent); }
.sentence-grammar.selected .sentence-grammar-row { border-color: var(--accent); margin-bottom: 6px; }
.sentence-grammar-text {
    flex: none;
    font-size: 15px;
    padding: 1px 10px;
    border-radius: 999px;
    background: var(--surface);
}
.sentence-grammar.selected .sentence-grammar-text { background: var(--accent); color: var(--on-accent); }
.sentence-grammar-points { display: flex; flex-direction: column; gap: 2px; flex: 1; min-width: 0; }
.sentence-grammar-point { display: flex; align-items: baseline; gap: 6px; flex-wrap: wrap; }
.sentence-grammar-point .pattern { font-size: 14px; }
/* A grammar pattern with its kana reading on a line under it. */
.pattern-stack { display: inline-flex; flex-direction: column; align-items: flex-start; }
.pattern-reading { font-size: 12px; font-weight: normal; color: var(--subtext); line-height: 1.3; }
/* The words a generic pattern stands for (誰か・何か), under it. */
.pattern-covers { font-size: 12px; font-weight: normal; color: var(--subtext); line-height: 1.3; opacity: 0.85; }
.sentence-grammar-point .meaning { font-size: 13px; color: var(--subtext); }
/* A point the breakdown often reads wrong: shown, but muted and marked. */
.sentence-grammar-point.unsure .pattern,
.sentence-grammar-point.unsure .meaning { opacity: 0.7; }
.sentence-grammar-point .unsure-badge {
    font-size: 11px;
    padding: 0 6px;
    border-radius: 999px;
    border: 1px dashed var(--subtext);
    color: var(--subtext);
}
.sentence-grammar-row .grammar-chevron { flex: none; color: var(--subtext); transition: transform 0.15s; }
.sentence-grammar-row .grammar-chevron.open { transform: rotate(180deg); }
/* The Grammar list's header: folds the points the sentence doesn't show. */
.sentence-grammar-fold {
    display: flex; align-items: center; gap: 6px;
    padding: 0; border: none; background: transparent; cursor: pointer;
    margin-bottom: 8px;
}
.sentence-grammar-fold .section-title { margin-bottom: 0; }
.sentence-grammar-fold .grammar-chevron { margin-left: 0; transition: transform 0.15s; }
.sentence-grammar-fold .grammar-chevron.open { transform: rotate(180deg); }
.sentence-grammar-fold:hover .section-title, .sentence-grammar-fold:hover .grammar-chevron { color: var(--accent); }
/* The word being built: one box per kanji. */
.finder-word {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 12px;
    padding: 10px 12px;
    margin-bottom: 14px;
}
.word-slots { display: flex; align-items: center; gap: 6px; flex: 1; flex-wrap: wrap; min-width: 0; }
.word-slots .slot {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 44px;
    height: 48px;
    padding: 0 4px;
    border-bottom: 2px solid var(--accent);
    font-size: 30px;
    line-height: 1;
}
.word-slots .slot.empty { color: var(--border); border-bottom-color: var(--border); }
.word-actions { display: flex; gap: 6px; align-items: center; margin-left: auto; }
.word-actions button.primary { display: inline-flex; align-items: center; gap: 6px; }
/* Selected parts and their kanji stay in view under the top bar while
   more parts are picked further down. */
.finder-matches {
    position: sticky;
    top: 56px;
    z-index: 5;
    background: var(--bg);
    border: 1px solid var(--accent);
    border-radius: 12px;
    padding: 10px 12px;
    margin-bottom: 14px;
    box-shadow: 0 6px 16px color-mix(in srgb, var(--bg) 70%, transparent);
}
.matches-head { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
.matches-head .count { font-size: 12px; margin-left: 4px; }
.matches-head .clear { margin-left: auto; }
.matches-error { display: flex; align-items: center; gap: 8px; margin-top: 8px; font-size: 13px; color: var(--red); }
.kanji-results {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 10px;
    max-height: 30vh;
    overflow-y: auto;
}
.kanji-hit {
    width: 52px;
    height: 52px;
    padding: 0;
    font-size: 30px;
    font-weight: 400;
    line-height: 1;
    border: 1px solid var(--border);
    border-radius: 8px;
}
.kanji-hit:hover:not(:disabled) { border-color: var(--accent); color: var(--accent); opacity: 1; }
.part-tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(44px, 1fr));
    gap: 6px;
}
.part-btn {
    height: 44px;
    padding: 0;
    font-size: 22px;
    font-weight: 400;
    line-height: 1;
    border: 1px solid var(--border);
    border-radius: 8px;
}
.part-btn:hover:not(:disabled) { border-color: var(--accent); opacity: 1; }
.part-btn.selected { background: var(--accent); color: var(--on-accent); border-color: var(--accent); }
.part-btn.small { width: 36px; height: 36px; min-height: 0; font-size: 18px; }
.part-btn:disabled { opacity: 0.2; }
.all-parts .part-tiles { margin-bottom: 14px; }
.stroke-head {
    margin: 0 0 6px;
    padding-bottom: 4px;
    border-bottom: 1px solid var(--border);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--subtext);
}
@media (max-width: 540px) {
    .part-tiles { grid-template-columns: repeat(auto-fill, minmax(40px, 1fr)); }
    .part-btn { height: 40px; min-height: 0; font-size: 20px; }
    .kanji-hit { width: 46px; height: 46px; min-height: 0; font-size: 26px; }
}

.toolbar {
    display: flex;
    gap: 10px;
    align-items: center;
    margin-bottom: 16px;
    flex-wrap: wrap;
}
.toolbar input[type="search"] { flex: 1; min-width: 200px; }
.toolbar .count { color: var(--subtext); font-size: 13px; white-space: nowrap; }
/* Word List: filter buttons and the sort menu share one row, phone included. */
.list-controls { flex-wrap: nowrap; }
.list-controls .seg-tabs { flex: 1; flex-wrap: nowrap; }
.list-controls .sort-select {
    width: auto;
    flex: 0 0 auto;
    padding: 6px 10px;
    font-size: 13px;
}

/* ── Forms ───────────────────────────────────────────────────────── */
.form-row {
    display: grid;
    grid-template-columns: 1fr;
    gap: 6px;
    margin-bottom: 14px;
}
.form-row > label {
    font-size: 13px;
    font-weight: 500;
    color: var(--text);
}
.form-row .hint { font-size: 12px; color: var(--subtext); }

/* An on/off switch: the label, then a pill whose knob slides right when on. */
.switch-row {
    display: flex; align-items: center; justify-content: space-between; gap: 12px;
    font-size: 13px; font-weight: 500; color: var(--text); cursor: pointer;
}
input.switch {
    /* Undo the general input look (border, padding, width) that offsets the knob. */
    appearance: none; -webkit-appearance: none; flex: none; margin: 0;
    border: none; padding: 0; box-shadow: none;
    width: 40px; height: 22px; border-radius: 11px;
    background: color-mix(in srgb, var(--subtext) 65%, black);
    position: relative; cursor: pointer;
    transition: background 0.15s;
}
input.switch::after {
    content: ""; position: absolute; top: 3px; left: 3px;
    width: 16px; height: 16px; border-radius: 50%; background: #fff;
    box-shadow: 0 1px 2px rgb(0 0 0 / 0.3);
    transition: transform 0.15s;
}
input.switch:checked { background: var(--accent); }
input.switch:checked::after { transform: translateX(18px); background: var(--on-accent); }
input.switch:focus { box-shadow: none; }
input.switch:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

/* A number between − and +: one box, its parts borderless. */
.stepper {
    display: inline-flex; align-items: stretch; justify-self: start;
    height: 36px; overflow: hidden;
    background: var(--card); border: 1px solid var(--border); border-radius: 8px;
}
.stepper:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 25%, transparent);
}
.stepper button {
    width: 36px; padding: 0; border-radius: 0;
    background: transparent; color: var(--subtext);
    font-size: 18px; line-height: 1;
    user-select: none; -webkit-user-select: none; -webkit-touch-callout: none;
}
.stepper button:hover:not([aria-disabled="true"]),
.stepper button:focus-visible {
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    color: var(--accent); opacity: 1; outline: none;
}
.stepper button:active:not(:disabled) { transform: none; }
.stepper button[aria-disabled="true"] { opacity: 0.35; cursor: default; }
.stepper input {
    width: 3.6em; padding: 0; border: none; border-radius: 0;
    background: transparent; text-align: center; font-variant-numeric: tabular-nums;
    appearance: textfield; -moz-appearance: textfield;
}
/* The box sets the height. No room for the buttons on a phone: the number
   is typed there. */
.stepper button, .stepper input { min-height: 0; }
@media (max-width: 540px) {
    .stepper { height: 40px; }
    .stepper button { display: none; }
    .stepper input { width: 3.4em; }
}
.stepper input:focus { box-shadow: none; }
.stepper input::-webkit-inner-spin-button,
.stepper input::-webkit-outer-spin-button { -webkit-appearance: none; margin: 0; }

/* ── Settings › Appearance: theme picker ─────────────────────────── */
.palette-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 10px;
}
button.palette-option {
    display: flex;
    flex-direction: column;
    padding: 0;
    background: transparent;
    border: 2px solid var(--border);
    border-radius: 10px;
    overflow: hidden;
    text-align: left;
}
button.palette-option.active { border-color: var(--accent); }
.palette-preview {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
}
.palette-card {
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 8px 10px;
    border: 1px solid;
    border-radius: 6px;
}
.palette-kanji { font-size: 22px; line-height: 1.2; }
.palette-reading { font-size: 12px; }
.palette-dots { display: flex; align-items: center; gap: 5px; }
.palette-pill { font-size: 11px; font-weight: 600; padding: 1px 8px; border-radius: 999px; margin-right: 4px; }
.palette-dot { width: 10px; height: 10px; border-radius: 50%; }
.palette-name {
    padding: 7px 12px;
    font-size: 13px;
    font-weight: 500;
    color: var(--text);
    background: var(--card);
    border-top: 1px solid var(--border);
}
button.palette-option.active .palette-name { color: var(--accent); }

/* ── Hero search ─────────────────────────────────────────────────── */
.hero-search input[type="search"] {
    padding: 14px 18px;
    border-radius: 12px;
}

/* ── Review-specific ─────────────────────────────────────────────── */
.review-card {
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 14px;
    padding: 18px 20px;
}
.review-card .face {
    padding: 36px 16px;
    text-align: center;
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
    margin: 12px 0 16px;
}
.review-card .face .word { font-size: 36px; font-weight: 600; letter-spacing: 1px; }
.review-card .face .kanji-face { font-size: 72px; font-weight: 500; line-height: 1.1; }
.review-card .face .grammar-formation { font-size: 22px; font-weight: 600; line-height: 1.5; }
.grammar-front-example { margin-top: 14px; font-size: 18px; line-height: 1.5; }
.grammar-back { margin-top: 12px; }
.grammar-back-meaning { font-size: 17px; margin-bottom: 8px; }
.lookup-back { font-size: 13px; margin-bottom: 10px; }
.grammar-back .link { margin-top: 12px; font-size: 13px; }
/* Grammar review start: one button per mode, each starts a session. */
.review-modes {
    display: flex; flex-direction: column; gap: 8px;
    max-width: 420px; margin: 16px auto 0;
}
.review-mode {
    display: flex; align-items: center; gap: 12px;
    width: 100%; text-align: left; padding: 12px 16px;
    border-radius: 12px; border: 1px solid var(--border);
    background: var(--card); color: var(--text); cursor: pointer;
}
.review-mode.last { border-color: var(--accent); }
.review-mode:hover:not(:disabled) { border-color: var(--accent); background: var(--surface); }
.review-mode:disabled { opacity: 0.5; cursor: default; }
.review-mode-text { display: flex; flex-direction: column; gap: 2px; flex: 1; }
.review-mode-name { font-size: 15px; font-weight: 600; }
.review-mode-helper { font-size: 13px; color: var(--subtext); }
.review-mode-count { font-size: 18px; font-weight: 600; color: var(--accent); }
.review-mode:disabled .review-mode-count { color: var(--subtext); }
/* Kanji writing card: the word with its kanji blanked, then the hints. */
.writing-prompt .writing-meanings { margin-top: 8px; font-size: 13px; }
/* Drawing pad: 280px matches PAD_PX in draw_pad.rs; the SVG lets the div
   take the pointer so coordinates are always the div's. */
.draw-pad-wrap { display: flex; flex-direction: column; align-items: center; gap: 6px; margin-top: 12px; }
.draw-pad {
    width: 280px; height: 280px; flex: none;
    /* A shadow, not a border: offsetX starts inside the border. */
    box-shadow: inset 0 0 0 1px var(--border); border-radius: 12px;
    background: var(--surface);
    touch-action: none; user-select: none; -webkit-user-select: none;
    cursor: crosshair;
}
.draw-pad-box { display: flex; flex-direction: column; align-items: flex-end; }
.draw-pad-play {
    display: inline-flex; padding: 4px 6px; margin-bottom: 2px;
    background: transparent; color: var(--subtext);
}
.draw-pad-play:hover { color: var(--accent); }
.draw-pad svg { width: 100%; height: 100%; display: block; pointer-events: none; }
.draw-pad .guide { stroke: var(--border); stroke-width: 0.4; stroke-dasharray: 2 2; }
.draw-pad polyline { fill: none; stroke-linecap: round; stroke-linejoin: round; }
.draw-pad .drawn polyline { stroke: var(--text); stroke-width: 4; }
.draw-pad.revealed .drawn polyline { opacity: 0.45; }
.draw-pad .reference polyline {
    stroke: var(--accent); stroke-width: 3;
    stroke-dasharray: 1; stroke-dashoffset: 1;
    animation: draw-stroke 0.5s ease-in-out forwards;
}
.draw-pad .reference polyline.missing { stroke: var(--red); }
@keyframes draw-stroke { to { stroke-dashoffset: 0; } }
.draw-pad .stroke-nums text { font-size: 6px; fill: var(--subtext); }
.draw-pad-actions { gap: 16px; justify-content: center; }
.draw-pad .trace polyline { stroke: var(--subtext); stroke-width: 3; opacity: 0.25; }
.draw-pad.revealed .drawn polyline.ok { stroke: var(--green); opacity: 0.6; }
.draw-pad.revealed .drawn polyline.slip { stroke: var(--yellow); opacity: 0.8; }
.draw-pad.revealed .drawn polyline.wrong { stroke: var(--red); opacity: 0.8; }
.check-result { display: flex; flex-direction: column; align-items: center; gap: 2px; font-size: 14px; }
.check-result .ok { color: var(--green); font-weight: 600; }
.check-fault { color: var(--subtext); }
.draw-practice { display: flex; flex-direction: column; align-items: center; gap: 10px; }
.draw-pad-actions button.outline.active { background: var(--accent); color: var(--on-accent); }
.kanji-lookup { display: block; margin-top: 8px; padding-left: 0; }
/* Production: English prompt, typed answer, the check's banner. */
.review-card .face.grammar-prompt { padding: 28px 12px; }
.grammar-prompt-en { font-size: 22px; line-height: 1.4; }
.grammar-prompt-meaning { margin-top: 10px; font-size: 14px; }
.grammar-answer { display: flex; flex-direction: column; gap: 10px; margin-top: 12px; }
.grammar-answer-input { font-size: 20px; padding: 10px 14px; }
.grammar-answer-actions { justify-content: flex-end; gap: 8px; flex-wrap: wrap; }
.grammar-verdict { border-radius: 8px; padding: 8px 12px; font-size: 14px; border-left: 3px solid var(--border); background: color-mix(in srgb, var(--subtext) 10%, transparent); }
.grammar-verdict.close { border-left-color: var(--yellow); }
.grammar-verdict.miss { border-left-color: var(--red); }
.grammar-verdict.ok { border-left-color: var(--green); margin-bottom: 8px; }
.grammar-verdict.register { border-left-color: var(--blue); margin-top: 8px; }
.grammar-your-answer { font-size: 18px; margin-bottom: 8px; }
.grammar-your-answer .muted { font-size: 13px; }
/* What the answer has and the reference lacks, and the other way round. */
.diff-extra { background: color-mix(in srgb, var(--red) 25%, transparent); border-radius: 3px; text-decoration: line-through; text-decoration-color: var(--red); }
.diff-missing { text-decoration: underline wavy var(--yellow); text-underline-offset: 4px; }
.diff-optional { opacity: 0.45; }
.grammar-example .muted { font-size: 13px; }
.grammar-back-point { margin-top: 10px; }
.grammar-cap { margin-top: 10px; font-size: 13px; }
/* The words hint: word, reading, meaning, one per line. */
.grammar-words { list-style: none; padding: 0; margin: 10px 0 0; display: flex; flex-direction: column; gap: 4px; }
.grammar-words li { display: flex; align-items: baseline; gap: 10px; flex-wrap: wrap; }
.grammar-words .w { font-size: 17px; font-weight: 600; }
.grammar-words .r { color: var(--subtext); font-size: 13px; }
.grammar-words .g { font-size: 14px; }
.grammar-words-none { margin-top: 10px; font-size: 13px; }
/* Grammar training: the setup, then a sentence with its point blanked. */
.train-setup { display: flex; flex-direction: column; gap: 14px; }
.train-modes { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
.train-modes button {
    padding: 12px; border-radius: 12px; border: 1px solid var(--border);
    background: var(--card); color: var(--text); font-size: 15px; font-weight: 600;
}
.train-modes button.active { border-color: var(--accent); color: var(--accent); }
.train-summary { display: flex; align-items: center; justify-content: space-between; gap: 8px; font-size: 14px; }
.train-settings { display: flex; flex-direction: column; gap: 14px; margin: 0; }
.train-setup .page-tabs { margin-bottom: 0; }
.train-setup > .page-tabs button { padding: 5px 9px; }
.train-settings button.link:first-child { padding-left: 0; }
.train-range { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 14px; }
.train-points { max-height: 420px; overflow-y: auto; }
.train-points .word-row { cursor: pointer; }
.train-row input[type="checkbox"] { width: auto; margin: 0; flex-shrink: 0; }
.train-sentence { font-size: 22px; line-height: 1.7; }
.train-blank {
    display: inline-block; min-width: 4em; margin: 0 4px; padding: 0 6px;
    border-bottom: 2px solid var(--accent); color: var(--accent); text-align: center;
}
.train-base { font-size: 15px; color: var(--subtext); }
.train-actions { justify-content: flex-end; gap: 8px; flex-wrap: wrap; margin-top: 16px; }
.train-links { display: flex; flex-wrap: wrap; }
.train-links button.link { font-size: 13px; }
.train-links button.link:first-child { padding-left: 0; }
.train-actions .train-links { margin-right: auto; }
/* The point under an answer: one line, its explanation folded. */
.train-point {
    display: flex; align-items: baseline; gap: 8px; width: 100%; margin-top: 10px;
    padding: 6px 0; background: transparent; color: var(--subtext); text-align: left;
    /* Buttons do not inherit the font, and theirs may lack Japanese. */
    font-family: inherit; font-weight: 400;
}
.train-point:hover:not(:disabled) { color: var(--text); opacity: 1; }
.train-point .w { color: var(--text); font-size: 16px; font-weight: 600; flex-shrink: 0; }
.train-point .g { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 13px; }
/* The full explanation unfolds on the card, like the lookup expansion panel. */
.grammar-full { animation: expand-in 0.18s ease-out; }
@media (prefers-reduced-motion: reduce) { .grammar-full { animation: none; } }
.kanji-back { display: flex; flex-direction: column; gap: 6px; align-items: center; text-align: center; font-size: 15px; }
.kanji-back .meanings { font-size: 18px; font-weight: 600; }
.kanji-back .kanji-parts { display: flex; flex-wrap: wrap; justify-content: center; align-items: flex-start; gap: 8px; margin-top: 6px; }
.kanji-back .kanji-part { display: flex; flex-direction: column; align-items: center; gap: 6px; }
.kanji-back .part { display: flex; flex-direction: column; align-items: center; gap: 2px; min-width: 64px; padding: 6px 10px; border: 1px solid var(--border); border-radius: 8px; background: transparent; color: var(--text); font-weight: 400; }
.kanji-back button.part { border-style: dashed; }
.kanji-back button.part.open { border-style: solid; border-color: var(--accent); }
.kanji-back .part .el { font-size: 24px; line-height: 1.1; }
.kanji-back .part .m { max-width: 10em; overflow: hidden; display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; text-align: center; font-size: 12px; color: var(--subtext); }
.kanji-back .mnemonic { margin-top: 8px; max-width: 32em; text-align: center; font-style: italic; color: var(--subtext); }
/* Part roles as inset edge bars, so they combine with each other and with the
   dashed (expandable) / accent (open) border: radical = left, sound = bottom. */
.kanji-back .part { --radical-mark: color-mix(in srgb, var(--blue) 45%, transparent); --sound-mark: color-mix(in srgb, var(--yellow) 45%, transparent); }
.kanji-back .part.radical { box-shadow: inset 2px 0 0 var(--radical-mark); }
.kanji-back .part.sound { box-shadow: inset 0 -2px 0 var(--sound-mark); }
.kanji-back .part.radical.sound { box-shadow: inset 2px 0 0 var(--radical-mark), inset 0 -2px 0 var(--sound-mark); }
.kanji-back .used-in { margin-top: 6px; display: flex; flex-direction: column; align-items: center; gap: 4px; width: 100%; }
.kanji-back .used-word { max-width: 100%; }
.review-card .kanji-facts { font-size: 12px; }
.kanji-back .used-word summary { cursor: pointer; font-size: 17px; list-style-position: inside; }
.kanji-back .used-word-info { display: flex; flex-direction: column; gap: 2px; font-size: 13px; color: var(--subtext); padding: 2px 0 6px; }
.kanji-back .used-word-info .reading { color: var(--text); font-size: 14px; }
.review-card .face .kanji-sub { color: var(--subtext); font-size: 22px; font-weight: 500; margin-top: 6px; letter-spacing: 1px; }
.review-card .face .reading { color: var(--subtext); font-size: 16px; margin-top: 6px; }
/* The particles the word takes, under it, and in its examples. */
.word-patterns { display: flex; flex-direction: column; align-items: center; gap: 4px; margin-top: 14px; }
.word-pattern { display: flex; flex-wrap: wrap; justify-content: center; align-items: baseline; column-gap: 12px; }
.word-pattern .jp { font-size: 18px; font-weight: 500; }
.word-pattern .en { color: var(--subtext); font-size: 13px; }
.review-card .particle { color: var(--accent); font-weight: 700; }
.review-card .face .recall-glosses { font-size: 16px; }
.review-card .face .recall-glosses .num { color: var(--subtext); margin-right: 4px; }

.subtabs {
    display: flex;
    gap: 4px;
    border-bottom: 1px solid var(--border);
    margin: 8px 0 12px;
}
.subtabs button {
    background: transparent;
    color: var(--subtext);
    border-radius: 0;
    border-bottom: 2px solid transparent;
    padding: 8px 12px;
    font-size: 13px;
}
.subtabs button:hover { color: var(--text); background: transparent; opacity: 1; }
.subtabs button.active { color: var(--accent); border-bottom-color: var(--accent); }

.rate-grid {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 8px;
}
.rate-grid button { padding: 12px 8px; font-size: 14px; font-weight: 600; }
.suggested-note { text-align: center; font-size: 13px; margin-bottom: 6px; }
.rate-grid button.suggested { outline: 3px solid var(--text); outline-offset: 2px; }

/* Keyboard-shortcut hints on the review buttons. Only shown where there is a
   real keyboard and pointer; touch devices would just see noise. */
.review-card kbd {
    margin-left: 8px;
    padding: 0 5px;
    border: 1px solid currentColor;
    border-radius: 4px;
    font: 11px/16px ui-monospace, monospace;
    opacity: 0.6;
}
@media (hover: none), (pointer: coarse), (max-width: 540px) { .review-card kbd { display: none; } }

.kanji-row {
    display: flex;
    gap: 14px;
    align-items: center;
    padding: 10px 0;
    border-bottom: 1px solid var(--border);
}
.kanji-row .literal {
    font-size: 32px;
    min-width: 48px;
    text-align: center;
    color: var(--accent);
}
.kanji-row .meta { display: flex; flex-direction: column; gap: 2px; font-size: 13px; }
.kanji-row .kanji-deck { margin-left: auto; }
.deck-buttons { display: flex; gap: 8px; flex-wrap: wrap; }
.kanji-deck { justify-content: flex-end; }

.example-row {
    padding: 10px 0;
    border-bottom: 1px solid var(--border);
}
.example-row .jp { font-size: 15px; }
/* An example whose words open their cards in place. */
.jp.tappable { cursor: pointer; }
.jp.tappable .tw { border-radius: 3px; }
.jp.tappable .tw:hover { text-decoration: underline dotted; text-underline-offset: 4px; }
.jp.tappable .tw.open { background: color-mix(in srgb, var(--accent) 22%, transparent); }
.example-note { font-size: 12px; margin-top: 4px; }
.example-panel {
    margin: 8px 0 4px; padding: 8px;
    border: 1px solid var(--border); border-radius: 8px;
    background: var(--surface);
}
.example-panel-point { margin-bottom: 8px; }
.unsure-note { font-size: 12px; color: var(--subtext); margin-bottom: 4px; display: flex; gap: 6px; align-items: center; }
.unsure-note .unsure-badge {
    font-size: 11px; padding: 0 6px; border-radius: 999px;
    border: 1px dashed var(--subtext);
}
.example-row .en { color: var(--subtext); font-size: 13px; margin-top: 2px; }
.example-row mark {
    background: color-mix(in srgb, var(--yellow) 60%, transparent);
    color: var(--text);
    padding: 0 3px;
    border-radius: 3px;
}

/* ── Grammar results (lookup page) ───────────────────────────────── */
/* Words and grammar interleaved, told apart by colour: blue words,
   green grammar, on the block's title and each card's left edge. */
.result-block { margin-top: 18px; }
.result-block:first-child, .row + .result-block, .hero-search + .result-block { margin-top: 0; }
.result-block.words > .section-title { color: var(--blue); }
.result-block.grammar-results > .section-title { color: var(--green); }
.result-block.words > .card { border-left: 3px solid var(--blue); }
.grammar-card { margin-bottom: 10px; border-left: 3px solid var(--green); }
.grammar-card .freq-badge {
    color: var(--green); border-color: color-mix(in srgb, var(--green) 50%, transparent);
    background: color-mix(in srgb, var(--green) 12%, transparent);
}
.grammar-head.clickable { cursor: pointer; }
/* Grammar page: a level's points in study order. */
.grammar-list-head { margin-bottom: 12px; }
.grammar-list-progress { font-size: 13px; }
.grammar-list-hide {
    display: inline-flex; align-items: center; gap: 6px;
    font-size: 13px; color: var(--subtext); white-space: nowrap; cursor: pointer;
}
.grammar-list-hide input { width: auto; margin: 0; }
.grammar-list-row { cursor: pointer; }
.grammar-list-row:hover .w { color: var(--green); }
.grammar-list-row .n { min-width: 2.2em; text-align: right; }
.grammar-list-row .freq-badge { flex-shrink: 0; }
.grammar-list-item + .grammar-list-item .grammar-list-row { border-top: 1px solid var(--border); }
.grammar-list-item .grammar-card { margin-top: 4px; }
.grammar-title { display: flex; gap: 8px; align-items: baseline; flex-wrap: wrap; }
.grammar-chevron {
    margin-left: auto; align-self: center; color: var(--subtext);
    display: inline-flex; transition: transform 0.15s ease;
}
.grammar-head.clickable:hover .grammar-chevron { color: var(--accent); }
.grammar-card.open .grammar-chevron { transform: rotate(180deg); }
.grammar-meaning {
    margin-top: 4px; line-height: 1.5;
    display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden;
}
.grammar-card.open .grammar-meaning { display: block; }
.grammar-deck { margin-top: 8px; }
.grammar-structure {
    display: inline-block; margin-top: 6px; padding: 2px 8px; border-radius: 6px;
    font-size: 13px; color: var(--subtext); background: color-mix(in srgb, var(--border) 35%, transparent);
}
.grammar-forms { margin-top: 6px; font-size: 12px; overflow-wrap: anywhere; }
.grammar-see { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; margin-top: 14px; font-size: 12px; }

.grammar-examples {
    margin-top: 6px; padding: 2px 12px;
    border-left: 3px solid color-mix(in srgb, var(--accent) 55%, transparent);
    background: color-mix(in srgb, var(--accent) 6%, transparent);
    border-radius: 0 6px 6px 0;
}
.grammar-example { padding: 8px 0; }
.grammar-example + .grammar-example { border-top: 1px solid color-mix(in srgb, var(--border) 60%, transparent); }
.grammar-example .jp { font-size: 15px; line-height: 1.6; }
.grammar-example .en { color: var(--subtext); font-size: 13px; margin-top: 2px; }
.audio-btn {
    display: inline-flex; align-items: center; vertical-align: -3px;
    margin-left: 6px; padding: 2px 4px;
    background: transparent; border: none; border-radius: 4px;
    color: var(--subtext); cursor: pointer;
}
.audio-btn:hover, .audio-btn.playing { color: var(--accent); }
.grammar-example mark {
    background: color-mix(in srgb, var(--yellow) 60%, transparent);
    color: var(--text); padding: 0 3px; border-radius: 3px;
}

.grammar-section { margin-top: 16px; }
.grammar-section-title {
    font-size: 11px; font-weight: 600; letter-spacing: 0.06em; text-transform: uppercase;
    color: var(--subtext); margin-bottom: 4px;
}
.grammar-patterns { list-style: none; font-size: 13px; line-height: 1.7; }
.grammar-patterns li { padding-left: 12px; position: relative; }
.grammar-patterns li::before { content: "·"; position: absolute; left: 2px; color: var(--subtext); }
/* A form in a formation line, and how to make it, unfolded under the line. */
.grammar-form {
    display: inline; padding: 0; border: 0; background: none; font: inherit; color: var(--accent); cursor: pointer;
    text-decoration: underline dotted; text-underline-offset: 4px;
}
.grammar-form[aria-expanded="true"] { text-decoration-style: solid; }
.grammar-form-rule {
    margin: 4px 0 8px; padding: 6px 10px; border-radius: 6px; line-height: 1.7; overflow-wrap: anywhere;
    background: color-mix(in srgb, var(--border) 35%, transparent);
}
.grammar-more-link { display: inline-block; margin-top: 14px; font-size: 12px; color: var(--accent); }
.grammar-p { font-size: 14px; line-height: 1.65; margin: 10px 0 6px; overflow-wrap: anywhere; }
/* A use's label above its examples: muted, so the eye lands on the Japanese. */
.grammar-use { color: var(--subtext); }
.grammar-notes { list-style: none; font-size: 14px; line-height: 1.65; margin: 6px 0; overflow-wrap: anywhere; }
.grammar-notes li { padding-left: 12px; position: relative; }
.grammar-notes li + li { margin-top: 6px; }
.grammar-notes li::before { content: "·"; position: absolute; left: 2px; color: var(--subtext); }

/* ── Table polish ────────────────────────────────────────────────── */
tbody tr:hover { background: color-mix(in srgb, var(--card) 50%, transparent); }
tbody tr td:first-child { font-weight: 500; }

/* ── Empty state with art ────────────────────────────────────────── */
.empty-state {
    text-align: center;
    padding: 56px 16px;
    color: var(--subtext);
}
.empty-state .glyph {
    display: flex;
    justify-content: center;
    font-size: 44px;
    color: var(--accent);
    opacity: 0.7;
    margin-bottom: 8px;
}
.empty-state .headline {
    font-size: 16px;
    color: var(--text);
    margin-bottom: 4px;
}
.empty-state .helper { font-size: 13px; }
.empty-state button { margin-top: 14px; }

/* ── Inline misc ─────────────────────────────────────────────────── */
.link {
    color: var(--blue);
    text-decoration: none;
}
.link:hover { text-decoration: underline; }

.pill {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    line-height: 1;
    padding: 3px 9px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    color: var(--accent);
    letter-spacing: 0.04em;
    text-indent: 0.04em;
}

.divider {
    border: none;
    border-top: 1px solid var(--border);
    margin: 12px 0;
}

.card.clickable { cursor: pointer; transition: border-color 0.12s, transform 0.04s; }
.card.clickable:hover { border-color: var(--accent); }
.card.clickable:active { transform: translateY(1px); }

/* ── Inline expansion panel under a selected EntryCard ────────────── */
.expansion-panel {
    background: var(--card);
    border: 1px solid var(--accent);
    border-top: none;
    border-radius: 0 0 10px 10px;
    padding: 12px 16px 16px;
    margin-top: -12px;      /* visually pull the panel up to attach to the card above */
    margin-bottom: 12px;
    animation: expand-in 0.16s ease-out;
}
@keyframes expand-in {
    from { opacity: 0; transform: translateY(-4px); }
    to   { opacity: 1; transform: translateY(0); }
}
.expansion-panel .subtabs { margin-top: 0; }
/* When a card is expanded, drop its bottom-rounding so the panel meets flush. */
.card.clickable:has(+ .expansion-panel) {
    border-bottom-left-radius: 0;
    border-bottom-right-radius: 0;
    border-color: var(--accent);
    margin-bottom: 0;
}

/* Detail revealed inside a staged card (panel nested under the
   word, not a sibling — so it needs a real top gap + divider, not the
   negative margin the sibling .expansion-panel uses). */
.entry-detail {
    margin-top: 12px;
    padding-top: 12px;
    border-top: 1px solid var(--border);
    animation: fade-in 0.16s ease-out;
}
@keyframes fade-in {
    from { opacity: 0; }
    to   { opacity: 1; }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_ids_are_unique() {
        for (i, p) in PALETTES.iter().enumerate() {
            assert!(
                PALETTES.iter().skip(i + 1).all(|q| q.id != p.id),
                "duplicate palette id {}",
                p.id
            );
        }
    }

    /// The web app's loading screen repeats each palette's background and
    /// text colours; a palette added or changed here must be there too.
    #[test]
    fn web_loading_screen_matches_palettes() {
        let html = include_str!("../../web/index.html");
        for p in PALETTES {
            for mode in [Mode::Dark, Mode::Light] {
                let c = p.colors(mode);
                let pair = format!("background: {}; color: {};", c.bg, c.text);
                assert!(
                    html.contains(&pair),
                    "index.html lacks {} {:?}: {pair}",
                    p.id,
                    mode
                );
            }
        }
    }

    #[test]
    fn unknown_palette_falls_back_to_default() {
        assert_eq!(Palette::by_id("nope").id, DEFAULT_PALETTE.id);
        assert_eq!(Palette::by_id("zinc").id, "zinc");
        assert_eq!(DEFAULT_PALETTE.id, "sumi");
    }

    #[test]
    fn theme_choice_round_trips() {
        for c in ThemeChoice::ALL {
            assert_eq!(ThemeChoice::from_id(c.id()), c);
        }
        assert_eq!(ThemeChoice::from_id(""), ThemeChoice::System);
    }
}
