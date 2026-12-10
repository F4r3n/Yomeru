export const PIN_DELAY_MS = 300;

/**
 * The popup's colours until the app's are known: Catppuccin Mocha, the app's
 * default theme. The app hands over its current ones as `popup_colors` in
 * storage (see `set_popup_colors` in app/core/src/platform.rs), and
 * content.ts puts them in a rule after this one.
 */
const DEFAULT_COLORS = `
  --surface: #1e1e2e; --card: #313244; --border: #45475a;
  --text: #cdd6f4; --subtext: #a6adc8; --accent: #cba6f7;
  --green: #a6e3a1; --red: #f38ba8; --blue: #89dceb;
`;

export const POPUP_CSS = `
.jp-popup {${DEFAULT_COLORS}}
.jp-popup {
  /* Numbers, inactive tabs, translations: a step below --subtext. */
  --muted: color-mix(in srgb, var(--subtext) 70%, var(--surface));
  position: fixed; max-width: 380px; min-width: 220px;
  display: flex; flex-direction: column; overflow: hidden;
  background: var(--surface); color: var(--text);
  border: 1px solid var(--border); border-radius: 8px;
  padding: 10px 14px;
  font-family: "Noto Sans JP", "Hiragino Sans", "Yu Gothic", sans-serif;
  font-size: 13px; line-height: 1.5;
  box-shadow: 0 4px 20px rgba(0,0,0,0.5);
  pointer-events: auto; z-index: 2147483647;
}
.jp-content { overflow-y: auto; flex: 1; min-height: 0; }
.jp-header { display: flex; align-items: baseline; gap: 6px; margin-bottom: 4px; flex-wrap: wrap; }
.jp-word   { font-size: 22px; font-weight: 600; color: var(--blue); }
.jp-reading { color: var(--green); font-size: 14px; }
.jp-kanji-sub { color: var(--subtext); font-size: 15px; font-weight: 500; }
.jp-freq { font-size: 10px; color: var(--subtext); border: 1px solid var(--border);
           border-radius: 999px; padding: 1px 7px; align-self: center; white-space: nowrap; }
.jp-pos-group { margin-left: auto; }
.jp-pos { font-size: 10px; background: var(--card); color: var(--accent);
          border-radius: 3px; padding: 1px 5px; margin-left: 3px; }
.jp-senses { margin: 4px 0 8px; }
.jp-gloss  { color: var(--text); margin: 2px 0; }
.jp-num    { color: var(--muted); margin-right: 4px; }
.jp-divider { border: none; border-top: 1px solid var(--card); margin: 8px 0; }
.jp-add-btn {
  background: var(--card); border: 1px solid var(--border); color: var(--accent);
  border-radius: 4px; padding: 3px 10px; cursor: pointer; font-size: 11px;
}
.jp-add-btn:hover { background: var(--border); }
.jp-add-btn:disabled { opacity: 0.5; cursor: default; }
.jp-add-btn--danger { border-color: var(--red); color: var(--red); }

.jp-pin-ring {
  position: absolute; top: 7px; right: 7px;
  line-height: 0; pointer-events: none;
}
.jp-ring-track {
  fill: none; stroke: var(--card); stroke-width: 2;
}
.jp-ring-fill {
  fill: none; stroke: var(--accent); stroke-width: 2;
  stroke-dasharray: 43.98; stroke-dashoffset: 43.98;
  animation: jp-ring-fill ${PIN_DELAY_MS / 1000}s linear forwards;
  transform-origin: 9px 9px; transform: rotate(-90deg);
}
@keyframes jp-ring-fill {
  to { stroke-dashoffset: 0; }
}
.jp-pin-dot { fill: var(--accent); }
.jp-tabs { display:flex; border-bottom:1px solid var(--card); margin-bottom:8px; }
.jp-tabs--bottom { border-bottom:none; border-top:1px solid var(--card); margin-bottom:0; margin-top:8px; }
.jp-tab {
  background:none; border:none; border-bottom:2px solid transparent;
  color:var(--muted); padding:4px 12px; cursor:pointer; font-size:12px;
  font-family:inherit; margin-bottom:-1px;
}
.jp-tabs--bottom .jp-tab { margin-bottom:0; margin-top:-1px; border-bottom:none; border-top:2px solid transparent; }
.jp-tab:hover { color:var(--text); }
.jp-tab--active { color:var(--text); border-bottom-color:var(--accent); }
.jp-tabs--bottom .jp-tab--active { border-bottom-color:transparent; border-top-color:var(--accent); }
.jp-kanji-list { display:flex; flex-direction:column; gap:8px; }
.jp-kanji-entry { padding:6px 0; border-top:1px solid var(--card); }
.jp-kanji-entry:first-child { border-top:none; padding-top:0; }
.jp-kanji-header { display:flex; align-items:baseline; gap:8px; margin-bottom:4px; }
.jp-kanji-char { font-size:32px; font-weight:600; color:var(--blue); line-height:1; }
.jp-kanji-meta { display:flex; align-items:center; gap:6px; }
.jp-kanji-strokes { font-size:11px; color:var(--muted); }
.jp-kanji-jlpt { font-size:10px; background:var(--card); color:var(--green); border-radius:3px; padding:1px 5px; }
.jp-kanji-readings { font-size:12px; color:var(--text); margin:2px 0; }
.jp-kanji-rdlabel { color:var(--muted); margin-right:4px; font-size:11px; }
.jp-kanji-meanings { font-size:12px; color:var(--green); margin-top:3px; }
.jp-kanji-mnemonic { font-size:12px; font-style:italic; color:var(--subtext); margin-top:3px; }
.jp-corpus { display:flex; flex-direction:column; gap:12px; padding:4px 0; }
.jp-corpus-ex { display:flex; flex-direction:column; gap:3px; }
.jp-corpus-jp { font-size:15px; color:var(--text); line-height:1.6; }
.jp-corpus-mark { background:color-mix(in srgb, var(--accent) 18%, transparent); color:var(--accent); border-radius:2px; padding:0 1px; }
.jp-corpus-en { font-size:13px; color:var(--muted); line-height:1.5; }
.jp-corpus-empty { font-size:13px; color:var(--muted); padding:8px 0; }
.jp-grammar { display:flex; flex-direction:column; gap:10px; }
.jp-grammar-entry { padding-top:8px; border-top:1px solid var(--card); }
.jp-grammar-entry:first-child { border-top:none; padding-top:0; }
.jp-grammar-term { font-size:19px; }
.jp-grammar-stack { display:inline-flex; flex-direction:column; }
.jp-grammar-reading { color:var(--green); font-size:12px; line-height:1.3; }
.jp-grammar-covers { color:var(--subtext); font-size:12px; line-height:1.3; }
.jp-grammar-meaning { color:var(--text); margin:2px 0 4px; }
.jp-grammar-structure { font-size:12px; color:var(--subtext); background:var(--card); border-radius:4px;
                        padding:2px 7px; display:block; width:fit-content; margin-bottom:6px; }
.jp-grammar-examples { display:flex; flex-direction:column; gap:8px; margin-top:4px;
                       padding-left:10px; border-left:2px solid var(--card); }
.jp-grammar-examples .jp-corpus-jp { font-size:14px; }
.jp-grammar-examples .jp-corpus-en { font-size:12px; }
.jp-grammar-examples rt { font-size:9px; color:var(--subtext); }
.jp-grammar-credit { font-size:10px; color:var(--muted); margin-top:2px; }
`;
