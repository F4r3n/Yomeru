/**
 * Lazy loading of the WASM engines.
 *
 * Each is fetched on first use and then cached for the life of the service
 * worker. Callers go through the `get*` accessors rather than touching the
 * instances, so "load it if it isn't loaded" can't be forgotten at a call site.
 *
 * The examples dictionary is the one that may legitimately be absent — its data
 * file is optional in a build — so its accessor returns null instead of
 * throwing, and one failure marks it unavailable rather than retrying on every
 * lookup.
 */

import type * as SrsWasm from "../../_generated/srs-wasm/srs_wasm.js";
import type * as KanjiWasm from "../../_generated/kanjidic-wasm/kanjidic_wasm.js";
import type * as ExamplesWasm from "../../_generated/examples-wasm/examples_wasm.js";
import type * as GrammarWasm from "../../_generated/grammar-wasm/grammar_wasm.js";
import { loadKanjiOverlays } from "../shared/kanji-overlays.ts";

export type SrsEngine = InstanceType<typeof SrsWasm.SrsEngine>;
export type KanjiDictionary = InstanceType<typeof KanjiWasm.KanjiDictionary>;
export type ExamplesDict = InstanceType<typeof ExamplesWasm.ExamplesDict>;
export type JmDictDictionary = InstanceType<typeof GrammarWasm.Dictionary>;
export type GrammarDictionary = InstanceType<typeof GrammarWasm.GrammarDictionary>;

/**
 * Loads a wasm-bindgen module and initialises it against its `_bg.wasm`.
 *
 * The `@vite-ignore` matters: `jsUrl` is an extension URL resolved at runtime,
 * so Vite must leave the import alone rather than trying to resolve it at build
 * time.
 */
async function loadModule<M>(dir: string, stem: string): Promise<M> {
  const jsUrl = browser.runtime.getURL(`_generated/${dir}/${stem}.js`);
  const binUrl = browser.runtime.getURL(`_generated/${dir}/${stem}_bg.wasm`);
  const mod = (await import(/* @vite-ignore */ jsUrl)) as M;
  await (mod as { default: (u: string) => Promise<unknown> }).default(binUrl);
  return mod;
}

/** Fetches one of the prebuilt binary indexes shipped in `data/`. */
async function loadData(file: string): Promise<Uint8Array> {
  const url = browser.runtime.getURL(`data/${file}`);
  const buf = await fetch(url).then((r) => r.arrayBuffer());
  return new Uint8Array(buf);
}

let srs: SrsEngine | null = null;
let kanji: KanjiDictionary | null = null;
let examplesDict: ExamplesDict | null = null;
let examplesUnavailable = false;

export async function getSrs(): Promise<SrsEngine> {
  if (!srs) {
    const mod = await loadModule<typeof SrsWasm>("srs-wasm", "srs_wasm");
    srs = new mod.SrsEngine();
  }
  return srs;
}

export async function getKanji(): Promise<KanjiDictionary> {
  if (!kanji) {
    const mod = await loadModule<typeof KanjiWasm>(
      "kanjidic-wasm",
      "kanjidic_wasm",
    );
    const dict = new mod.KanjiDictionary(await loadData("kanjidic.bin"));
    await loadKanjiOverlays(dict);
    kanji = dict;
  }
  return kanji;
}

/** Null when the examples data isn't present in this build. */
export async function getExamples(): Promise<ExamplesDict | null> {
  if (examplesDict || examplesUnavailable) return examplesDict;
  try {
    const mod = await loadModule<typeof ExamplesWasm>(
      "examples-wasm",
      "examples_wasm",
    );
    examplesDict = new mod.ExamplesDict(await loadData("examples.bin"));
  } catch {
    examplesUnavailable = true;
  }
  return examplesDict;
}

// ── JMdict and the grammar dictionary ────────────────────────────────────────
//
// Both live in the `grammar-wasm` module: the production answer check reads
// the sentence's words, so it needs JMdict in its own memory. The promises are
// kept rather than the results, so two callers at once share one load.

let grammarModule: Promise<typeof GrammarWasm> | null = null;

function getGrammarModule(): Promise<typeof GrammarWasm> {
  grammarModule ??= loadModule<typeof GrammarWasm>("grammar-wasm", "grammar_wasm").catch((e) => {
    grammarModule = null;
    throw e;
  });
  return grammarModule;
}

let jmdict: Promise<JmDictDictionary> | null = null;

export function getJmdict(): Promise<JmDictDictionary> {
  jmdict ??= (async () => {
    const mod = await getGrammarModule();
    return new mod.Dictionary(await loadData("jmdict.bin"));
  })().catch((e) => {
    // The next caller tries again.
    jmdict = null;
    throw e;
  });
  return jmdict;
}

/** Yomeru's own grammar, compiled from data/grammar.toml and shipped in
 * `data/` like the others: the load in progress or done. */
let grammar: Promise<GrammarDictionary | null> | null = null;

/** Null when the grammar data can't be loaded; the failure is logged once. */
export function getGrammar(): Promise<GrammarDictionary | null> {
  grammar ??= (async () => {
    const mod = await getGrammarModule();
    return new mod.GrammarDictionary(await loadData("grammar.bin"));
  })().catch((e) => {
    console.error("[yomeru] grammar dictionary load failed:", e);
    return null;
  });
  return grammar;
}

/**
 * Warms the two engines almost every session needs, so the first review or
 * kanji popup doesn't pay the load. Failures are logged and left to the
 * accessors to retry.
 */
export function warmUp(): void {
  getSrs().catch((e) => console.error("[yomeru] srs init failed:", e));
  getKanji().catch((e) => console.error("[yomeru] kanji init failed:", e));
}
