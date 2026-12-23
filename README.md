# Yomeru

<img src="extension/icons/icon.svg" width="64" height="64" alt="Yomeru icon">

Yomeru is an on-hover Japanese dictionary with spaced-repetition (SRS) review of vocabulary, kanji and grammar. It comes in three forms:

- **Firefox extension.** Hover over Japanese text on any page to see the reading, part of speech, and English definitions, then add the word to your deck.
- **Web app.** The same review, word list and lookup screens as a website, backed by `yomeru-server`.
- **Android app.** The same app with the dictionaries bundled, so lookup works offline.

An optional account (email + one-time code) syncs your deck between all three.

## Features

**Lookup**
- Hover any Japanese text → popup with reading, POS tags, glosses and word frequency
- Longest-match algorithm: hovering over a conjugated form like 食べられなかった finds 食べる
- A highlight shows exactly which characters were matched
- Kanji tab: on/kun readings, stroke count, JLPT level, meanings, and the kanji's parts (from KanjiVG) with a mnemonic phrase
- Examples tab: example sentences, simplest first
- Grammar tab: the grammar points the hovered text starts with (〜ている, 〜なければならない…), addable to your deck
- Words already in your deck are underlined on the page
- Select Japanese text → exact dictionary lookup
- Lookup screen with romaji input, homophones and search history
- Grammar lookup: each point with its meaning, how it attaches, explanation, notes, examples and related points
- Grammar: a New staging list and a deck list like the words', and a Coverage page with each JLPT level's points in study order (Bunpro's), with their place in your deck and "Add next 3"
- Sentence breakdown: paste a sentence to see its words (dictionary form and conjugation) and the grammar points it uses, folded under a Grammar header
- Kanji finder: pick the parts you see to find a kanji you can't type

**Review**
- [FSRS-7](https://github.com/open-spaced-repetition/fsrs-rs) scheduling with short learning steps, word → meaning and meaning → word cards, and a server-side optimizer that fits the weights to your answers
- Kanji review tab, plus drills for words and kanji you keep failing
- Grammar review: recognition cards (pattern + example → meaning) and writing cards (English → write the Japanese, or leave it empty to answer in your head)
- Session recaps, a stats page with an upcoming-reviews forecast and a year-long review heatmap with streaks, keyboard shortcuts for answering

**Study**
- Words: New Words staging with priorities, and a searchable word list
- Word coverage: the JLPT vocabulary in bands of the most used words, or by JLPT level, marked mature, young, learning or not started, with "Add next 10" and "I know it" to leave out words you already know (not reviewed, not underlined)"
- Kanji List: every kanji card with filters and sorting, the words using it, and a reset
- Kanji coverage: the 2,500 most frequent kanji, or kanji by school grade, marked mature, young, learning or not started

**Appearance**
- Light or dark, in four colour themes (Catppuccin, Sumi, Zinc, Graphite), shared with the hover popup

**Sync**
- Email + OTP login, delta sync between the extension, web app and Android app
- Without an account, the extension and Android app keep your deck on your device only
- JSON export/import of your deck

## Screenshots

### Hover popup (extension)

<table>
  <tr>
    <td><img src="img/popup.png" alt="Word tab" width="240"/></td>
    <td><img src="img/popup_kanji.png" alt="Kanji tab" width="240"/></td>
    <td><img src="img/popup_example.png" alt="Examples tab" width="240"/></td>
  </tr>
  <tr>
    <td align="center">Word</td>
    <td align="center">Kanji</td>
    <td align="center">Examples</td>
  </tr>
</table>

### App (web / Android / extension options page)

<table>
  <tr>
    <td><img src="img/app_review_answer.png" alt="Word review card" width="400"/></td>
    <td><img src="img/app_review_kanji_answer.png" alt="Kanji review card" width="400"/></td>
  </tr>
  <tr>
    <td align="center">Word review</td>
    <td align="center">Kanji review, with its mnemonic</td>
  </tr>
  <tr>
    <td><img src="img/app_review_home.png" alt="Review home with trouble words" width="400"/></td>
    <td><img src="img/app_stats.png" alt="Stats forecast" width="400"/></td>
  </tr>
  <tr>
    <td align="center">Trouble words to drill</td>
    <td align="center">Upcoming-reviews forecast</td>
  </tr>
  <tr>
    <td><img src="img/app_word_list.png" alt="Word list" width="400"/></td>
    <td><img src="img/app_lookup.png" alt="Romaji lookup" width="400"/></td>
  </tr>
  <tr>
    <td align="center">Word list</td>
    <td align="center">Lookup (romaji input)</td>
  </tr>
</table>

## Install

From the [Releases page](https://github.com/F4r3n/Yomeru/releases):

- **Firefox (143+):** download the signed `.xpi`, then open **about:addons** → gear icon → **Install Add-on From File**. It updates itself from later releases.
- **Android:** download the `.apk` and install it (allow installs from unknown sources when asked).

## Repository layout

Built with as much Rust as possible. Dictionary lookup, deinflection, sentence analysis and scheduling are Rust crates, compiled to WebAssembly for the extension. The extension's options page and the web/Android apps are written in [Dioxus](https://dioxuslabs.com/). The hover popup is a small Svelte component, and the rest of the JavaScript is a thin WebExtensions bridge.

| Path | What's there |
|---|---|
| `crates/` | Core Rust crates: `japanese-utils`, `deinflect`, `jmdict-*`, `kanjidic-*`, `examples-*`, `grammar-*`, `sentence-core`, `srs-*`. Each `-core` crate holds the logic, its `-wasm` crate exposes it to JavaScript, and `-build` crates turn the source data into binary indexes |
| `extension/` | Firefox extension: manifest, TypeScript background script and Svelte/TypeScript content script (hover popup) |
| `app/core/` | `yomeru-core`: the app logic without UI (card store, SRS, sync, settings, offline dictionary) |
| `app/shared/` | Dioxus UI, storage, sync and dictionary glue shared by every client |
| `app/extension/` | Extension toolbar popup / options page (Dioxus) |
| `app/web/` | Web app entry point (`yomeru-web`) |
| `app/android/` | Android app entry point (`yomeru-android`) |
| `server/` | `yomeru-server`: Axum + SQLite service for login, sync and dictionary lookup over HTTP |
| `data/` | Hand-written grammar dictionary (`grammar.toml`), kanji mnemonic phrases and plain part names laid over KANJIDIC, kanji frequency data, the generated `kanji-groups.tsv` (school grade + frequency rank) and `jlpt-words.tsv` (JLPT vocabulary, most used first) |
| `xtask/` | Build tasks (`cargo xtask …`) |

More detail: [`app/README.md`](app/README.md), [`server/README.md`](server/README.md), [`DEPLOY.md`](DEPLOY.md).

## Prerequisites (building from source)

- Firefox 143+
- Rust toolchain with the `wasm32-unknown-unknown` target: `rustup target add wasm32-unknown-unknown`
- [`wasm-pack`](https://rustwasm.github.io/wasm-pack/): `cargo install wasm-pack`
- Node.js + npm (for the extension's TypeScript/Svelte build)
- [Dioxus CLI](https://dioxuslabs.com/) for the web and Android apps: `cargo install dioxus-cli`
- Android SDK + NDK and `cargo-ndk` for the Android app (or Podman, see `app/android/podman-build.sh`)

With Nix, `nix develop` gives all of these except the Android tools, at the versions `Cargo.lock` needs.

## Build

```bash
# Full build: download JMdict, KANJIDIC2, KanjiVG and examples (if missing)
# → build binary indexes → compile WASM → build JS
cargo xtask build-all

# Rebuild WASM only (fast iteration)
cargo xtask build --profile dev

# Build only the dictionary indexes (jmdict.bin, kanjidic.bin, examples.bin, grammar.bin)
cargo xtask build-dicts

# Rebuild one index from an existing source file
cargo xtask build-dict --input JMdict_e

# Rebuild kanjidic.bin and data/kanji-groups.tsv
cargo xtask build-kanjidic

# Regenerate data/jlpt-words.tsv (JLPT vocabulary, ordered by use in Tatoeba)
cargo xtask build-jlpt

# Compile data/grammar.toml into grammar.bin
cargo xtask build-grammar

# Package the extension into release/
cargo xtask package

# Run tests (host crates only; WASM crates require wasm-pack)
cargo xtask test
```

Web and Android apps:

```bash
cd app/web && dx serve                          # web dev server (needs yomeru-server running)
cd app/android && dx serve --platform android   # run on a device or emulator
```

## Load in Firefox

1. Open `about:debugging#/runtime/this-firefox`
2. Click **Load Temporary Add-on**
3. Select `extension/manifest.json`

A temporary add-on shares the installed Yomeru's storage and sync login. To test without touching your real cards, run `cargo xtask dev`: it starts a dev-mode `yomeru-server` on `127.0.0.1:8081` with its own `yomeru-dev.db`, and opens Firefox on a separate profile (`extension/dev-profile`) with the extension loaded and already signed in to that server as `dev@yomeru.local`. Closing Firefox stops the server. A server URL already set in the profile is kept; delete `extension/dev-profile` to start over.

## Dictionary data

Word entries come from [JMdict](https://www.edrdg.org/jmdict/j_jmdict.html), kanji details from [KANJIDIC2](https://www.edrdg.org/kanjidic/kanjidic_doc.html), and example sentences from the EDRDG examples file (Tatoeba), all from the Electronic Dictionary Research and Development Group. Kanji parts come from [KanjiVG](https://kanjivg.tagaini.net/). Each source is compiled into a compact binary index: an FST for fast key lookup plus postcard-encoded entries.

**Data flow (extension):** `mousemove` (debounced 60 ms) → `extract_japanese_run(text, offset)` → `Dictionary.lookup_at(run)` (longest-match + deinflection via FST) → shadow DOM popup + CSS highlight, with grammar points matched by the background script (`grammar-wasm`) for the Grammar tab → "+ Add to SRS" → background script → IndexedDB → sync to `yomeru-server` when signed in.

## License

Yomeru's code is licensed under the [Apache License 2.0](LICENSE). If you redistribute it or build on it, keep the [NOTICE](NOTICE) file with your copy, as the license asks.

The kanji mnemonics and part names (`data/kanji-mnemonics.tsv`, `data/part-names.tsv`) and the grammar dictionary (`data/grammar.toml` and the `grammar.bin` built from it) are © F4r3n, licensed under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). Grammar examples carrying a `tatoeba` id are from [Tatoeba](https://tatoeba.org/), under [CC BY 2.0 FR](https://creativecommons.org/licenses/by/2.0/fr/).

The dictionary files the build produces are adapted from third-party data and keep that data's licenses:

| Source | Used for | License |
|---|---|---|
| [JMdict](https://www.edrdg.org/jmdict/j_jmdict.html), [KANJIDIC2](https://www.edrdg.org/kanjidic/kanjidic_doc.html) (EDRDG) | Words, kanji | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/), used in conformance with the [EDRDG licence](https://www.edrdg.org/edrdg/licence.html) |
| [KanjiVG](https://kanjivg.tagaini.net/) © Ulrich Apel | Kanji parts | [CC BY-SA 3.0](https://creativecommons.org/licenses/by-sa/3.0/) |
| [Tatoeba](https://tatoeba.org/), via the EDRDG examples file | Example sentences | [CC BY 2.0 FR](https://creativecommons.org/licenses/by/2.0/fr/) |
| [kanji-frequency](https://github.com/scriptin/kanji-frequency) © scriptin | Kanji frequency order (Wikipedia) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| [JLPT word lists](http://www.tanos.co.uk/jlpt/) © Jonathan Waller, matched to JMdict by [stephenmk/yomitan-jlpt-vocab](https://github.com/stephenmk/yomitan-jlpt-vocab) | Word coverage (`data/jlpt-words.tsv`) | [CC BY](https://creativecommons.org/licenses/by/4.0/); the JMdict matching [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) |

## Development

A significant portion of the code was written with AI assistance (Claude).
