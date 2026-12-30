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
/// `bg`, `text` and `accent` for its loading screen.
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

const BASE_CSS: &str = include_str!("base.css");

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

    /// The web app's loading screen repeats each palette's background, text
    /// and accent colours; a palette added or changed here must be there too.
    #[test]
    fn web_loading_screen_matches_palettes() {
        let html = include_str!("../../web/index.html");
        for p in PALETTES {
            for mode in [Mode::Dark, Mode::Light] {
                let c = p.colors(mode);
                let colors = format!(
                    "background: {}; color: {}; --accent: {};",
                    c.bg, c.text, c.accent
                );
                assert!(
                    html.contains(&colors),
                    "index.html lacks {} {:?}: {colors}",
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
