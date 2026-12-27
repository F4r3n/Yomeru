import { mount } from "svelte";
import { get } from "svelte/store";
import Popup from "./Popup.svelte";
import { popupStore } from "./popup-store";
import { getJapaneseAtPoint, isEditableAt } from "./detector";
import { initHighlight, setHighlight, clearHighlight } from "./highlight";
import { POPUP_CSS, PIN_DELAY_MS } from "./popup.css";
import {
  initSrsHighlighter,
  disableSrsHighlighter,
  enableSrsHighlighter,
} from "./srs-highlighter";
import { whenJapanese } from "./japanese-watch.ts";
import { debug } from "../shared/debug.ts";

// ── Types from wasm-pack generated declarations ───────────────────────────────
import type * as JmDictWasm from "../../_generated/jmdict-wasm/jmdict_wasm.js";
import type * as KanjidicWasm from "../../_generated/kanjidic-wasm/kanjidic_wasm.js";
import type { GrammarPopupMatch, WordEntry } from "../shared/types.ts";
import { preferredHeadword } from "../shared/dict.ts";
import { loadKanjiOverlays } from "../shared/kanji-overlays.ts";

type Dictionary = InstanceType<typeof JmDictWasm.Dictionary>;
type KanjiDictionary = InstanceType<typeof KanjidicWasm.KanjiDictionary>;

// ── WASM state ────────────────────────────────────────────────────────────────

let dictionary: Dictionary | null = null;
let wasmExtractRun: typeof JmDictWasm.extract_japanese_run | null = null;
let kanjiDictionary: KanjiDictionary | null = null;

async function initDictionary(): Promise<void> {
  try {
    const t0 = performance.now();

    const wasmJsUrl = browser.runtime.getURL(
      "_generated/jmdict-wasm/jmdict_wasm.js",
    );
    const wasmBinUrl = browser.runtime.getURL(
      "_generated/jmdict-wasm/jmdict_wasm_bg.wasm",
    );
    const wasm = (await import(
      /* @vite-ignore */ wasmJsUrl
    )) as typeof JmDictWasm;
    await wasm.default(wasmBinUrl);
    const t1 = performance.now();

    wasmExtractRun = wasm.extract_japanese_run;

    //Possible improvement allocate in the WASM memory and write into it
    //Issue in WASM the memory is not released after
    const binUrl = browser.runtime.getURL("data/jmdict.bin");
    const resp = await fetch(binUrl);
    if (!resp.ok) throw new Error(`fetch jmdict.bin: ${resp.status}`);
    const t2 = performance.now();

    const bytes = new Uint8Array(await resp.arrayBuffer());
    const t3 = performance.now();

    dictionary = new wasm.Dictionary(bytes);
    const t4 = performance.now();

    debug(
      `init: wasm=${(t1 - t0).toFixed(1)}ms fetch=${(t2 - t1).toFixed(1)}ms buffer=${(t3 - t2).toFixed(1)}ms parse=${(t4 - t3).toFixed(1)}ms total=${(t4 - t0).toFixed(1)}ms`,
    );

    initSrsHighlighter(dictionary);
  } catch (e) {
    console.error("[yomeru] Dictionary init failed:", e);
    throw e;
  }
}

async function initKanjiDictionary(): Promise<void> {
  try {
    const wasmJsUrl = browser.runtime.getURL(
      "_generated/kanjidic-wasm/kanjidic_wasm.js",
    );
    const wasmBinUrl = browser.runtime.getURL(
      "_generated/kanjidic-wasm/kanjidic_wasm_bg.wasm",
    );
    const wasm = (await import(
      /* @vite-ignore */ wasmJsUrl
    )) as typeof KanjidicWasm;
    await wasm.default(wasmBinUrl);

    const binUrl = browser.runtime.getURL("data/kanjidic.bin");
    const resp = await fetch(binUrl);
    if (!resp.ok) throw new Error(`fetch kanjidic.bin: ${resp.status}`);
    const bytes = new Uint8Array(await resp.arrayBuffer());

    const dict = new wasm.KanjiDictionary(bytes);
    await loadKanjiOverlays(dict);
    kanjiDictionary = dict;
  } catch (e) {
    console.error("[yomeru] KanjiDictionary init failed:", e);
    throw e;
  }
}

// ── Shadow DOM + Svelte popup ─────────────────────────────────────────────────

// Hold a persistent port to the background so it is never suspended while any tab is open.
browser.runtime.connect({ name: "keepalive" });

const shadowHost = document.createElement("div");
shadowHost.id = "yomeru-host";
Object.assign(shadowHost.style, {
  position: "fixed",
  zIndex: "2147483647",
  pointerEvents: "none",
  top: "0",
  left: "0",
});
document.documentElement.appendChild(shadowHost);

const shadowRoot = shadowHost.attachShadow({ mode: "closed" });

const styleEl = document.createElement("style");
styleEl.textContent = POPUP_CSS;
shadowRoot.appendChild(styleEl);

// The app's colour theme (Settings › Appearance) as CSS declarations, put
// after POPUP_CSS so they win over its defaults.
const themeEl = document.createElement("style");
shadowRoot.appendChild(themeEl);
function applyPopupColors(css: unknown): void {
  themeEl.textContent = typeof css === "string" ? `.jp-popup{${css}}` : "";
}
browser.storage.local.get("popup_colors").then((res) => {
  applyPopupColors((res as { popup_colors?: string }).popup_colors);
});
browser.storage.onChanged.addListener((changes, area) => {
  if (area === "local" && "popup_colors" in changes) {
    applyPopupColors(changes.popup_colors.newValue);
  }
});

mount(Popup, { target: shadowRoot });

// Keep pointer-events in sync with popup visibility.
popupStore.subscribe((state) => {
  shadowHost.style.pointerEvents = state.visible ? "auto" : "none";
});

// ── Highlight init ────────────────────────────────────────────────────────────

initHighlight();

function isJpChar(ch: string): boolean {
  const cp = ch.codePointAt(0) ?? 0;
  return (
    (cp >= 0x4e00 && cp <= 0x9fff) ||
    (cp >= 0x3400 && cp <= 0x4dbf) ||
    (cp >= 0x3041 && cp <= 0x309f) ||
    (cp >= 0x30a0 && cp <= 0x30ff) ||
    cp === 0x30fc
  );
}

// DOM Range uses UTF-16 code unit offsets; Rust uses Unicode code point offsets.
// These two converters bridge the gap for texts containing non-BMP characters
// (e.g. emoji like 🌟 that occupy two UTF-16 code units but one Rust char).

function utf16ToCodePoint(text: string, utf16: number): number {
  let cp = 0;
  let i = 0;
  while (i < utf16 && i < text.length) {
    const code = text.charCodeAt(i);
    i += code >= 0xd800 && code <= 0xdbff ? 2 : 1;
    cp++;
  }
  return cp;
}

function codePointToUtf16(text: string, cp: number): number {
  let i = 0;
  let n = 0;
  while (n < cp && i < text.length) {
    const code = text.charCodeAt(i);
    i += code >= 0xd800 && code <= 0xdbff ? 2 : 1;
    n++;
  }
  return i;
}

// ── Enabled state ─────────────────────────────────────────────────────────────

let enabled = true;

browser.storage.local.get("enabled").then((res) => {
  enabled = (res as { enabled?: boolean }).enabled ?? true;
  if (enabled) loadWhenNeeded();
});

browser.storage.onChanged.addListener((changes, area) => {
  if (area !== "local" || !("enabled" in changes)) return;
  enabled = changes.enabled.newValue ?? true;
  if (!enabled) {
    stopWaiting?.();
    popupStore.forceHide();
    clearHighlight();
    lastLookedUp = null;
    disableSrsHighlighter();
  } else {
    loadWhenNeeded();
    enableSrsHighlighter();
  }
});

// ── Hover detection ───────────────────────────────────────────────────────────

let lastLookedUp: string | null = null;
let hideTimer: ReturnType<typeof setTimeout> | null = null;
let hoverTimer: ReturnType<typeof setTimeout> | null = null;
let pinTimer: ReturnType<typeof setTimeout> | null = null;
let wasOverPopup = false;

// composedPath includes shadowHost whenever the event originates inside the
// shadow root (even with mode:"closed"), so this reliably detects hover over
// the popup regardless of the shadow host's zero layout size.
document.addEventListener(
  "mousemove",
  (e) => {
    if (!enabled) return;
    clearTimeout(hoverTimer!);
    if (e.composedPath().includes(shadowHost)) {
      clearTimeout(hideTimer!);
      wasOverPopup = true;
      return;
    }
    // Mouse just left the popup — dismiss it regardless of pin state.
    if (wasOverPopup) {
      wasOverPopup = false;
      popupStore.forceHide();
      clearHighlight();
      lastLookedUp = null;
      return;
    }
    hoverTimer = setTimeout(() => handleHover(e), 60);
  },
  { passive: true },
);

document.addEventListener("mouseleave", () => {
  scheduleHide();
});

async function handleHover(e: MouseEvent): Promise<void> {
  if (!enabled || !dictionary) return;
  if (isEditableAt(e.clientX, e.clientY)) {
    scheduleHide();
    return;
  }

  const hit = getJapaneseAtPoint(e.clientX, e.clientY);
  if (!hit) {
    scheduleHide();
    return;
  }

  // caretPositionFromPoint returns a UTF-16 code unit offset; Rust's
  // extract_japanese_run expects a Unicode code point offset. Convert once
  // and keep cpOffset (code points) for all Rust calls throughout this function.
  let cpOffset = utf16ToCodePoint(hit.nodeText, hit.utf16Offset);
  let text = wasmExtractRun!(hit.nodeText, cpOffset);

  if (!text && cpOffset > 0) {
    cpOffset -= 1;
    text = wasmExtractRun!(hit.nodeText, cpOffset);
  }
  if (!text) {
    scheduleHide();
    return;
  }

  type LookupResult = {
    entries: WordEntry[];
    match_len: number;
  } | null;
  let cachedResult: LookupResult = null;

  if (cpOffset > 0) {
    const textBack = wasmExtractRun!(hit.nodeText, cpOffset - 1);
    if (textBack) {
      const resultBack = dictionary.lookup_at(textBack) as LookupResult;
      const resultFwd = dictionary.lookup_at(text) as LookupResult;
      if ((resultBack?.match_len ?? 0) > (resultFwd?.match_len ?? 0)) {
        cpOffset -= 1;
        text = textBack;
        cachedResult = resultBack;
      } else {
        cachedResult = resultFwd;
      }
    }
  }

  clearTimeout(hideTimer!);

  try {
    const result = (cachedResult ?? dictionary.lookup_at(text)) as LookupResult;
    if (!result?.entries?.length) {
      scheduleHide();
      return;
    }

    const entry = result.entries[0];
    // Display/log headword honours kana-preference (matches the popup card);
    // the kanji tab still needs a kanji-bearing form to extract chars from.
    const hw = preferredHeadword(entry) || text;
    const kanjiSource = entry.kanji_forms?.[0]?.text ?? hw;

    // Always refine the highlight to the exact dictionary match length,
    // even when the word hasn't changed (phase 1 used the full run).
    const utf16Start = codePointToUtf16(hit.nodeText, cpOffset);
    const utf16End = codePointToUtf16(
      hit.nodeText,
      cpOffset + (result.match_len ?? 0),
    );

    const wordRange = new Range();
    wordRange.setStart(hit.node, utf16Start);
    wordRange.setEnd(hit.node, utf16End);
    const wordRect = wordRange.getBoundingClientRect();

    if (hw === lastLookedUp) {
      // Still on the word: keep the highlight on the pattern if the popup
      // opened on it.
      const shown = get(popupStore);
      const len = shown.grammarFirst && shown.grammar ? shown.grammar.matchLen : result.match_len;
      const end = codePointToUtf16(hit.nodeText, cpOffset + (len ?? 0));
      setHighlight(hit.node, utf16Start, end - utf16Start);
      return;
    }
    setHighlight(hit.node, utf16Start, utf16End - utf16Start);
    lastLookedUp = hw;

    const kanjiEntries = kanjiDictionary
      ? ((kanjiDictionary.lookup_many(
          kanjiSource,
        ) as import("../shared/types.ts").KanjiEntry[]) ?? [])
      : [];

    popupStore.show(
      result.entries as unknown as import("../shared/types.ts").WordEntry[],
      kanjiEntries,
      wordRect.width > 0 ? wordRect.left  : e.clientX,
      wordRect.width > 0 ? wordRect.right : e.clientX,
      wordRect.height > 0 ? wordRect.top    : e.clientY - 20,
      wordRect.height > 0 ? wordRect.bottom : e.clientY,
    );

    // The highlight grows to the pattern when the popup opens on it.
    lookupGrammar(text, hw, result.match_len ?? 0, (match) => {
      const end = codePointToUtf16(hit.nodeText, cpOffset + match.matchLen);
      setHighlight(hit.node, utf16Start, end - utf16Start);
    });

    // 300 ms dwell on the same word before the popup pins.
    clearTimeout(pinTimer!);
    pinTimer = setTimeout(() => popupStore.pin(), PIN_DELAY_MS);

    browser.runtime.sendMessage({
      type: "LOG_LOOKUP",
      payload: {
        word: hw,
        reading: entry.reading_forms?.[0]?.text ?? "",
      },
    });
  } catch (err) {
    console.error("[yomeru] Lookup error:", err);
  }
}

function scheduleHide(): void {
  clearTimeout(pinTimer!);
  clearTimeout(hideTimer!);
  // 150 ms grace period so the mouse can travel from the word to the popup.
  hideTimer = setTimeout(() => {
    popupStore.forceHide();
    clearHighlight();
    lastLookedUp = null;
  }, 150);
}

/**
 * Asks the background for the grammar point `text` starts with, and adds it
 * to the popup if the popup still shows `shownFor`. `onFirst` runs when the
 * pattern is longer than `wordLen` and the popup opens on it.
 */
function lookupGrammar(
  text: string,
  shownFor: string,
  wordLen: number,
  onFirst?: (match: GrammarPopupMatch) => void,
): void {
  browser.runtime
    .sendMessage({ type: "GRAMMAR_LOOKUP", payload: { text } })
    .then((res: { match: GrammarPopupMatch | null } | undefined) => {
      const match = res?.match ?? null;
      if (!match || lastLookedUp !== shownFor) return;
      const first = match.matchLen > wordLen;
      popupStore.setGrammar(match, first);
      if (first) onFirst?.(match);
    })
    .catch((e) => console.error("[yomeru] grammar lookup failed:", e));
}

// ── Selection lookup ──────────────────────────────────────────────────────────

document.addEventListener("mouseup", async (e) => {
  if (!enabled) return;
  const sel = window.getSelection();
  if (!sel || sel.isCollapsed) return;
  const text = sel.toString().trim();
  if (!text || text.length > 50 || ![...text].some((c) => isJpChar(c))) return;

  try {
    // Not loaded yet, or the Japanese is where the page isn't watched.
    if (!dictionary) await ensureDictionaries();
    if (!enabled || !dictionary) return;
    const allEntries = dictionary.lookup(text) as WordEntry[];
    // Keep only entries where the selected text is the primary kanji or reading form.
    // This avoids showing unrelated entries that merely list the selected kanji as
    // an obscure alternative spelling.
    const primary = allEntries.filter(
      (e) =>
        e.kanji_forms[0]?.text === text ||
        (e.kanji_forms.length === 0 && e.reading_forms[0]?.text === text),
    );
    const entries = primary.length > 0 ? primary : allEntries;
    if (entries?.length) {
      const kanjiEntries = kanjiDictionary
        ? ((kanjiDictionary.lookup_many(
            text,
          ) as import("../shared/types.ts").KanjiEntry[]) ?? [])
        : [];
      const selRect = sel.rangeCount > 0 ? sel.getRangeAt(0).getBoundingClientRect() : null;
      popupStore.show(
        entries as unknown as import("../shared/types.ts").WordEntry[],
        kanjiEntries,
        selRect?.width  ? selRect.left   : e.clientX,
        selRect?.width  ? selRect.right  : e.clientX,
        selRect?.height ? selRect.top    : e.clientY - 20,
        selRect?.height ? selRect.bottom : e.clientY,
      );
      lastLookedUp = text;
      // Opens on the pattern only when it is the whole selection.
      lookupGrammar(text, text, [...text].length - 1);
    }
  } catch (err) {
    console.error("[yomeru] Selection lookup error:", err);
  }
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    clearTimeout(pinTimer!);
    popupStore.forceHide();
    clearHighlight();
    lastLookedUp = null;
  }
});

// ── Lazy init (once the page shows Japanese, or on a selection) ──────────────

let dictPromise: Promise<void> | null = null;
let kanjiPromise: Promise<void> | null = null;

function ensureDictionaries(): Promise<void> {
  if (!dictPromise) {
    kanjiPromise ??= initKanjiDictionary().catch((e) => {
      kanjiPromise = null;
      throw e;
    });
    dictPromise = initDictionary().catch((e) => {
      dictPromise = null;
      throw e;
    });
  }
  return dictPromise;
}

let stopWaiting: (() => void) | null = null;

/**
 * Loads the dictionaries once the page shows Japanese text. Each page holds
 * its own copy, tens of megabytes, which most pages would never use.
 */
function loadWhenNeeded(): void {
  stopWaiting?.();
  stopWaiting = whenJapanese(() => {
    // Logged where it failed; a selection tries again.
    ensureDictionaries().catch(() => {});
  });
}
