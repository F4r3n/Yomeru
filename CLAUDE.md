# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

```bash
# Full rebuild: download dict (if missing) → build binary index → compile WASM modules
cargo xtask build-all

# Rebuild WASM modules only (fast iteration, dev profile)
cargo xtask build --profile dev

# Rebuild binary dictionary index from existing JMdict_e XML
cargo xtask build-dict --input JMdict_e

# Download JMdict_e.gz from EDRDG and decompress (skips if already present)
cargo xtask download-dict

# Run tests for all host crates (excludes WASM crates which require wasm-pack)
cargo xtask test

# Run tests for a single crate
cargo test -p deinflect

# After changing the lookup: compare it with its plain reference on the full
# dictionary (JMDICT_BIN built with jmdict-types/full) and examples.utf
JMDICT_BIN=path/to/jmdict.bin cargo test --release -p jmdict-core --test real_dict -- --ignored

# Compile data/grammar.toml into extension/data/grammar.bin (also part of
# build-all, build-dicts and build); `cargo test -p grammar-core` compiles it too
cargo xtask build-grammar

# Speak the grammar examples into audio/grammar/*.opus with a running VOICEVOX
# engine (podman run -p 127.0.0.1:50021:50021 docker.io/voicevox/voicevox_engine:cpu-latest);
# only missing files are made, names come from grammar_core::audio
cargo xtask grammar-audio

# Run all benchmarks (deinflect + japanese-utils)
cargo bench -p deinflect -p japanese-utils

# Run jmdict-core benchmarks (requires test-utils feature)
cargo bench -p jmdict-core --features test-utils

# Sentence breakdown (Analyzer::analyze and its stages: lattice,
# segment_and_hand, grammar) on 200 Tanaka sentences (`short`) and ~200-char
# news paragraphs (`long`); needs a full jmdict.bin
JMDICT_BIN=~/.cache/yomeru-sentence/jmdict-full.bin cargo bench -p sentence-core

# Breakdown output unchanged by a speed-up/refactor: record a local snapshot
# first (SENTENCE_GOLDEN_UPDATE=1), then compare after the change
JMDICT_BIN=~/.cache/yomeru-sentence/jmdict-full.bin cargo test --release -p sentence-core --test golden -- --ignored

# Download the corpora the ignored tests measure on (examples.utf, and Kyoto's
# typo dataset as jwtd-test.jsonl; both kept out of git)
cargo xtask prepare

# Which particles each JLPT verb takes in the Tanaka corpus, to choose the
# patterns of data/word-particles.tsv from; writes target/word-particles.tsv
JMDICT_BIN=~/.cache/yomeru-sentence/jmdict-full.bin cargo test --release -p jmdict-core --test word_particles -- --ignored

# Train answers' typo check: `real_typos` counts what it catches, `tanaka` the
# right answers it asks about
JMDICT_BIN=extension/data/jmdict.bin cargo test --release -p answer-check --test roles -- --ignored --nocapture

# Build extension TypeScript/Svelte (requires node + npm)
cargo xtask build-js
# or directly:
cd extension && npm install && npm run build
```

## Crate map

| Crate | Role |
|---|---|
| `japanese-utils` | Char classification, `extract_japanese_run(text, char_offset)` — returns from offset forward; `romaji` (romaji → kana, search matching) |
| `jmdict-types` | `WordEntry`, `Sense`, `PartOfSpeech` — shared serde types |
| `jmdict-build` | Offline CLI: JMdict XML → binary index; lookup table stores **byte offsets**, not element indices |
| `deinflect` | BFS suffix-replacement, depth ≤ 3; `deinflect` / `Deinflector::run` give the forms, `deinflect_with_reasons` / `run_with_reasons` add each form's `Reasons` (bitset of `Reason`: causative, passive, volitional…) |
| `jmdict-core` | Pure-Rust JMdict runtime: `init`, `lookup`, `lookup_longest_match` (returns `(entries, match_len)` where `match_len` = chars in surface form), `lookup_prefix`, `find_in_text` |
| `jmdict-wasm` | Thin `#[wasm_bindgen]` shim over `jmdict-core` (exposes the `Dictionary` JS class) |
| `kanjidic-core` / `kanjidic-wasm` | Same core/shim split: core exposes `init_from_bytes`, `lookup_one`, `lookup_many`; wasm adds the JS class |
| `examples-core` / `examples-wasm` | Same split for example sentences |
| `grammar-core` | Yomeru's own `data/grammar.toml` → `grammar.bin` (`compile`, feature `build`), and `GrammarDict` (`lookup`, `by_id`, `lookup_longest_match`, `hover_match`, `search`, `lookup_prefix`). Shipped like JMdict |
| `grammar-wasm` | WASM wrapper over `grammar-core` + `sentence-core` for the extension background (`GrammarDictionary` JS class). Also exports `jmdict-wasm`'s `Dictionary`: the answer check needs JMdict in the same memory, so the background loads it from here; content scripts use the smaller `jmdict-wasm` |
| `answer-check` | How a typed grammar answer compares with its example (`blank`, word roles, politeness, `train` session). Pure: callers look the words up; `yomeru-core`'s `grammar::judge` does it with the app's `DictClient` |
| `sentence-testkit` | What `sentence-core`'s tests, reports and bench share: loading the full dictionaries, the corpus sentences, `on_all_cores` |
| `srs-core` | Stateless FSRS-7 (via `fsrs` 7, with rs-fsrs-style learning steps): `new_card`, `review_card` (+ `_with_retention` / `_with` for custom retention or weights), `default_weights`, `valid_weights`, `filter_due` |
| `srs-wasm` | WASM wrapper for srs-core |
| `yomeru-api` | The JSON of the dictionary endpoints (`/api/*`), shared by the server, the app's `HttpDict` and the extension's messages. Generic over the entries: the server serializes archived ones uncopied, clients read owned ones. The sync types are not here (see `testdata/sync/`) |
| `yomeru-core` (`app/core`) | The app's logic with no UI and no Dioxus: card store (IndexedDB/SQLite), SRS, sync, settings, `Platform` (dict + settings traits; `DictClient::grammar_search` for grammar), offline `LocalDict`. Functions needing the dictionary/settings take `&Platform` |
| `yomeru-shared` (`app/shared`) | Dioxus UI over `yomeru-core`; re-exports its modules and wraps `&Platform` functions with versions reading it from Dioxus context |

Native consumers (server, app, benches) depend on the `-core` crates. The `-wasm` crates exist only to expose those cores to JavaScript. Cargo crate names match the `extension/_generated/<crate>/<crate>_module.js` paths in the manifest — renaming a `-wasm` crate would also break extension JS imports.

## Binary dictionary format (`jmdict.bin`)

`JMDI` magic + version byte, then three length-prefixed blobs:
1. FST bytes — maps headword/reading → group index
2. Lookup table (postcard `Vec<Vec<u32>>`) — group index → list of **byte offsets** into entries blob
3. Entries blob — each entry is a `u32 LE` length prefix followed by postcard-encoded `WordEntry`

`get_entry(idx)` in `dictionary.rs` treats `idx` as a byte offset into the entries blob.

## Deinflection + lookup flow

`lookup_longest_match(text, max_chars)` iterates char boundaries longest-first. For each prefix it enqueues the surface form and all deinflected candidates (tagged with the prefix's char count). Returns `(Vec<WordEntry>, match_len)` for the first FST hit.
