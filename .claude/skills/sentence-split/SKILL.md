---
name: sentence-split
description: Improve the sentence breakdown (the Sentence tab's word split and grammar points) from a Japanese text the user pastes. Run the text through the segmenter and grammar analysis, read every sentence for wrong splits, wrong entries and wrong or missing grammar points, then fix them one category at a time, each change measured against the Tanaka corpus. Trigger when the user pastes Japanese text to check the sentence split / breakdown / segmentation, or asks to verify or improve how sentences are split or analyzed.
---

# Sentence split improvement

The Sentence tab shows a sentence's words (`crates/jmdict-core/src/segment.rs`,
a cost lattice) and its grammar points (`crates/sentence-core/src/`, with
`data/grammar.toml`). A pasted text is a test set: find where the breakdown is
wrong, then fix the code without making the corpus worse.

## Tools (this folder)

Everything uses the full dictionary at `~/.cache/yomeru-sentence/jmdict-full.bin`
(a `jmdict-types/full` build: the reports need it). Missing? `./setup.sh` builds it
(and fetches `JMdict_e` / `examples.utf` if absent). Reports go in the same folder.

- `split.sh FILE`: the breakdown of every sentence of FILE: words (with the
  deinflection: `なった(なる Past)`) and grammar points (`Text`, `Conjugation`,
  `Slot`, `Read` + the point's id), and `phrase:` lines: an expression JMdict
  lists whole (と言った, 雨が降る) shown split, with its split.
- `score.sh TAG [COSTS]`: corpus scores; writes `seg-TAG.tsv`, `gram-TAG.tsv`.
  - segmentation: word / boundary F1, right entry on matched words, sentences
    split exactly as the corpus; then the same **conventions aside** (では vs
    で|は, に|なる, 成功|する, 行き|たい, the gold's leading digits): the line
    to watch, since most raw disagreements are the corpus' conventions.
    `seg-TAG.tsv` lists only the rest;
  - grammar: examples of `grammar.toml` found exactly / overlap / missed, and
    other matches per sentence (noise: lower is better); then the same with
    **conventions** aside (our span holds the mark or sits in it, and is the
    entry's pattern as written, conjugated, or its slots: の間に for a mark
    間に). `gram-TAG.tsv` lists only the rest.
  `COSTS` (`word=900,particle_head=1200`) tries other `segment::Costs` values
  without editing code: use it to sweep a new cost before fixing its value.
- `compare.sh OLD NEW [N]`: what moved between two runs: corpus words newly
  wrong (`>`) and newly right (`<`), counted, then the grammar examples that
  changed. The scores say *whether*, this says *what*.
- `corpus.sh TAG`: the breakdown of 15,000 Tanaka sentences (the held-out
  tenth), kept as `corpus-TAG.out`; `compare-corpus.sh OLD NEW [N]`: the
  grammar points gained (`+`) and lost (`-`) between two, counted, with N
  sentences each, then the words split otherwise. `score.sh` can't see a point
  lost where nothing is marked: run both.
- `at-commit.sh COMMIT COMMAND…`: runs a command in a checkout of a commit, for
  a baseline not taken in time: `at-commit.sh main .claude/skills/sentence-split/corpus.sh base`.
- `compare-analyzers.sh [gsd|pud]`: whether tapping a content word gives its
  JMdict entry, ours against MeCab's and Sudachi's, on UD Japanese corpora
  labelled apart from Tanaka. Where words split is a convention and isn't
  scored; a longer word JMdict lists counts, apart. Each word's readings are
  in `~/.cache/yomeru-sentence/analyzers/{gsd,pud}/report.tsv` (ours, MeCab,
  Sudachi): sort ours by count to find the next bug (あり read as 蟻). Tune on
  gsd only: pud is the final check.
- `probe.sh words=… at=… sentences=… costs=…`:
  - `words=とき,時`: entries with that spelling, frequency rank (`pri`, 0 is
    the commonest) and classes;
  - `at=文:3`: every candidate word starting at char 3 of 文, with its cost
    (the node cost only; connections come on top);
  - `sentences=文`: the lattice's split with each word's class.

The scripts run `cargo test --profile measure`, on every core: `cargo fmt`
first, then about 5 s to build after a change, 15 s for `score.sh` and a few
seconds for `split.sh` on thousands of sentences. The first `at-commit.sh`
builds everything.

## Workflow

1. **Save the text** to the scratchpad (`text.txt`) and run `split.sh` on it.
2. **Read every sentence as a native reader would.** List what's wrong:
   - **A, segmentation**: a word split wrong (実行され as one word, な|どの
     for など|の) or the right split with the wrong entry (担う for に|なった,
     とき as 解く instead of 時, 通う for 通る);
   - **B, grammar points misplaced**: a point found where it doesn't apply
     (から "from" inside だから, にしろ "whether" on にする + imperative);
   - **C, grammar points missing**: a point that's there but not found, or not
     written yet (then it's a grammar-points skill entry).
   Show the user the list grouped by category, each with the sentence, what
   it shows and what it should, and a guess at the cause. **Ask which to fix**
   before editing (the user wants to discuss first), and commit between
   categories when they say so (commit-with-jj skill).
3. **Baseline**: `score.sh base` and `corpus.sh base` before any change.
4. **Per issue**: diagnose → change → measure → keep or revert.
   - Diagnose with `probe.sh`: compare the costs of the wrong path and the
     right one (`at=` at each word start). Each word's node cost plus the
     connection costs (`Costs::connection`) decides; ties go either way.
   - Change the smallest thing that explains the issue (see **Where fixes
     go**).
   - Measure: `score.sh <tag>`, then `compare.sh base <tag>`, the same with
     `corpus.sh` and `compare-corpus.sh`, and re-run
     `split.sh` (or a `BREAKDOWN` of the one sentence) to see it fixed.
   - **Keep** a change only when the sentence is fixed and the corpus isn't
     worse: F1, exact split and grammar exact within 0.1 of the baseline,
     and the newly wrong rows in `compare.sh` aren't real regressions.
     **Revert** it otherwise and try a narrower condition; after two or three
     tries, report it as a known limit.
   - The corpus has its own conventions (とした is one word, とする; のうち
     can be either): when a fix is right for the text but the corpus reads
     the other way, the lattice can't tell them apart without context; don't
     force it, list it.
   - Add a unit test for each kept fix where one fits: `deinflect` rules
     (`crates/deinflect/src/lib.rs` tests), grammar flags and filters
     (`crates/sentence-core/src/tests.rs`, with its small fixture dictionary:
     add the words a test needs).
5. **Finish**: `cargo xtask test`, `cargo clippy -q -p <touched crates>
   --all-targets` (the wasm-only app crates have their own clippy errors on
   the host; ignore those), restart the API server if it's running (TaskStop,
   then the run-web-dev command) so the UI shows the change.
6. **Report**: a table of each issue (sentence, before, now), the scores
   before/after, the attempts reverted and why, what's still open. Don't
   commit until the user asks.

## Where fixes go

Segmentation (`segment.rs`):
- **The split is learned weights on the hand costs.** `segment()` runs
  `segment/learned.rs`: an averaged perceptron (Collins 2002; Kudo et al.
  2004's features) trained on the corpus boundaries we trust, its weights in
  `crates/jmdict-core/data/segment-weights.bin`. The model says where words
  split; the hand costs then choose each word's entry and class within those
  boundaries. `segment_with` is the hand costs alone (the phrase and
  expression splits use it). So:
  - a cost or lattice change moves the hand costs under weights trained on
    the old ones: measure it, then **retrain** and measure again before
    keeping it:
    `JMDICT_BIN=… SEG_MODEL_OUT=/tmp/m.tsv SEG_WEIGHTS_OUT=$PWD/crates/jmdict-core/data/segment-weights.bin cargo test --release -p jmdict-core --features train --test segmentation train_segmenter -- --ignored --nocapture`
    (about 20 min; nine tenths of the corpus, `score.sh` scores the tenth
    left; the path must be absolute: the test runs in the crate's folder);
  - `SEG_HAND=1 score.sh TAG` scores the hand costs alone, and `probe.sh
    sentences=` prints both splits when they differ;
  - a corpus convention the learner shouldn't copy goes in `convention()`
    (tests/segmentation.rs), which training leaves free: an adjective's
    さ noun (大きい{大き} さ) is one.
- **The right split, the wrong entry at the same cost** (いる as 要る): a pair
  in `segment/ties.rs`, `(entry that loses, entry that wins)`, for exact ties
  only. Tanaka is slanted (23% of it starts with 彼) and only 3% of its labels
  were checked by hand, so a pair needs more than its word: right in general,
  and not contradicted by a corpus labelled apart from it (UD Japanese GSD;
  PUD, 1000 sentences, is kept for the final check and must not be tuned on).
  JMdict's frequency tags were tried instead: four times more broken than fixed.
- **No candidate** for the right word (書か before ざる, 通ってる): candidate
  generation: `extra_forms` (stems the deinflector doesn't give), or a
  rule in `crates/deinflect/src/rules.rs`. A deinflect rule applies
  everywhere (the popup, the grammar lookup): check it doesn't swallow
  something a grammar point needs (a ざる → ず rule made 辞めざる one word
  and broke ざるを得ない's matches).
- **Wrong path cheaper**: a cost. `Costs` holds them (with a `with()` key
  each, so `score.sh TAG key=N` sweeps it); `connection(prev, node)` adds
  costs by the previous word's class; node costs come from `push_nodes`
  (frequency, kana spelling of a kanji word, extra form).
  Things learned the hard way:
  - a broad condition breaks fixed expressions: exempt
    `Class::Expression` (では|ない, に|なった);
  - frequency tags can sit on the kanji spelling only (時 tagged, とき not);
  - IPADIC's word costs on nouns, verbs and adjectives were tried and
    removed (2026-12-09): they moved 3 words in ~6800 of the corpus;
  - the corpus keeps some kanji + particle expressions whole (人気がある,
    に対して) and splits others (と言った, 雨が降る): no cost can follow it
    (`phrase` past ~800 is a cliff). The breakdown splits them for display
    instead (`segment::split_phrase`, `Breakdown::phrases`), after the
    grammar is read on the whole expression; the corpus scores the lattice
    and doesn't see it;
  - the class a word leaves in the lattice decides the next connection
    (a する noun read with its する must leave `Verb`, or とき after
    アクセスできない pays the noun-after-noun cost);
  - a node flag on a whole class can hit an innocent word of it (とき is
    kana for 時, so a "kana for kanji" cost hit it too).
Grammar (`sentence-core`, `data/grammar.toml`):
- Prefer per-point data over code: `after` (what it follows), `final`,
  `continues`, `no_suru`, `homographs`. Edit `grammar.toml` the way the
  grammar-points skill says (python `str.replace` with count asserts, never
  Read the whole file); `check.py` in that skill validates it.
- A general rule in `sentence-core` (a filter for every point) is a last resort: it
  failed before (に before する dropped for all points broke 抜きにしましょう).

## Last scores

2026-12-21, retrained weights shipped (m12): conventions aside F1 98.0,
exact 92.0% (was 91.1), grammar exact 97.2%, implausible words 104 (was
116); the real/fresh/news gold sets: noise 389, missed 204 (the old
weights on the same code: 380, 207). What made the retrain pay: the hand
costs fixed first (a retrain copies the corpus's merges where they win),
our particle edges inside a corpus word trained as required, and no word
feature for a ます-stem (ではある's weight read ではあり|得ない). Retrains
drift: score every one, never ship on the corpus numbers alone. The gold
sets were marked for to-naru (102) and the particles a split phrase now
shows; the と of 〜となる isn't to-particle (none of 124 is marked), and
a point covering a conjugation drops its ta-form (となった, くなった).
`compare.sh OLD NEW`: `<` is fixed by NEW, `>` broken by it.
news14 (drawn 2026-12-21, unseen when the code was written): found 97.3%,
right 96.1% (25 noise of 647, 0.25 per sentence), against 98.8 / 97.7 on
average over news1-13, which fixes were measured on: ~1.5 points of
overfitting. Its errors by count: 間 read as aida in a section (賢島間) or
name (4); として / としている read as the wrong と point (4); で after a
noun as the て form (2) and でも as demo (2); 前の as mae-ni (2); a point
inside a word (心当たり, 隔たり, 売り上げる: 3); ており never found (te-oru
lacks the stem: 3). Not scored but common: kanji names cut into single
kanji (加野, 酒井, 橋下, 宮古島, 御前崎: 11 sentences); 行った as 行く for
行う (2). Mark the next set the same way (draw_news.py, then judge every
shown point) before trusting the old sets' numbers. Since fixed: aida
needs の or その before it (間 after a noun is かん), te-oru lists
ており, lone kanji in a row read as one name (`join_lone_kanji`): noise
405, missed 212 with news14 counted (21 and 14 of it).
Precision
of all shown points, judged by hand on 100 random corpus sentences: ~88%
(45 wrong of 390), ~96% after the fixes of 2026-11-20 (about 15 of 372). Always take a fresh baseline: these move with every change.

## Open issues

Known, not fixed yet (2026-11-20). Check they still happen before working
on one; remove an entry once fixed.

Segmentation:
- **Noun/verb ties**: a kana noun and a verb or adjective at the same node
  cost, and the noun wins: よいのか as 宵 (not 良い). Needs a cost pass,
  measured with `score.sh`. (して as 仕手 was its Noh sense's `uk`: a
  sense with a field no longer waives `kana_for_kanji`.)
- 置いたらいいか as 置いた|ら|いい|か (still, 2026-12-09); やっつけておいで
  as おい|で; 行くってば as 行|くって. (上手だし and 今なお read right now.)
- 乗り違えた: JMdict has no 乗り違える, so it is 乗り|違えた.
- Digits (2026-12-22): `segment/numbers.rs` joins a number to the word
  after it once the model has split, where JMdict lists the whole (２人,
  １日中, ２度と); no retrain needed. One it doesn't list stays a gap
  (１００|人, ６|年), its 人, 名, 分, 度 given the counter's entry
  (`COUNTERS`). Still open: Latin letters are gaps (ＣＤ is left out);
  ２、３日 shows 日 as "Sunday"; １,０００ is a gap.
- 2つの赤字の1つ shows tsu-tsu (つ〜つ is for verb stems only).
- そうですね after an adjective's stem (おいし|そうですね) is the
  Expression, so sou-da-appearance isn't found; 聞いたりします is one word.
- 持ってって (持っていって) reads as ている; してったら as ている + たら.
- A Text point running to a conjugated word's end hides one inside it:
  があったら is ga-aru, and its たら isn't shown.
- ku-adverb on a noun + に (罪に, 危険に): can't tell from 簡単に.
- 家のとなりに reads の|と|なりに: 隣 loses to と + なりに (2026-12-21).
- After the m12 retrain: 喜び|のあまり; 自分|でも as でも; 太平洋上 shows
  jou. (A noun of a word, の and a な adjective, 目の不自由, now shows its
  の whatever the weights: `split_no_compound`. Splitting the nouns whose
  last word's gloss shows in theirs too, 目の前, was tried: 14 noise, the
  gold sets keep 男の子, 木の葉, 念の為 whole.)
- Kansai (2026-12-19): 行か|へん, 飲まな|あかん read now
  (`extra_form_nodes`); ウ音便 past and te-form
  (買うた, もろた) are deinflect rules; Kansai で / や skip commas and
  digits (`ends_right`) and don't take the copula's noun exception
  (`fits_after`: おい|で). Still open: 行かなあかんで (噛んで wins:
  行|かなあ|かんで), せえへん is a JMdict entry so へん isn't shown in it,
  言うて|たで, 早よ before せ (早|よせ), bare ちゃう shown as てしまう.
  The irregular stems (せえ|へん, 来え|へん, けえ, 見い|ひん, せな|あかん)
  were read once and dropped as too rare for their code.

Grammar points (breakdown):
- Names (2026-12-09): kanji before an honorific read as one name
  (`unknown_name`), so 田中さん is no longer 田|中 "throughout". Still
  open: a one-kanji word before a 2-kanji name (夜|加藤さん reads 夜加藤,
  the shape of 加奈子), a given name JMdict lists (山田太郎 as 山|田|太郎),
  大垣先生 as 大|垣. The corpus drops names, so `score.sh` can't see these;
  retraining after the change cost recall on the news sets (reverted).
  Since 2026-12-21 the model's lone kanji in a row join after the decode
  (加|野 → 加野; numerals, counters, 彼/時… and a tail 島/駅/氏/前… stay
  apart). Still open: a name whose kanji the model reads as a word
  (御前|崎, 姉歯秀|次元).
- 副詞＋と (`to-adverb`, 2026-12-31): JMdict's `adv-to` on a word's first
  sense tells it (`segment::to_adverb`); `tests/to_adverb.rs` holds the
  cases. Still open:
  - 会社を転々とした shows を〜とする "treat as" too, which should give way
    as とする does (`adverbs_to`; a slot point, so it needs its own check);
  - 彼を友達とする shows とする "suppose" beside を〜とする: hide it where
    を〜とする is found, measured on the corpus first;
  - はっきりとは: とは stays one word, so a tap on it opens the dictionary
    entry, with the points as buttons;
  - 自然と涙が出た reads と "and": 自然 is first a noun (自然と人間);
  - だんだんと, たっぷりと, ガクッと before some verbs (だんだんと暖かく,
    たっぷりとる) show no card on と; some are the verb とる;
  - 嵯峨と改姓した, a name, reads as an adverb.
- は〜が across a relative clause (はコンサートが始まるのを…).
- 待たされた is 待たす + passive, not causative-passive: a short causative
  (待たす) and a transitive verb (鳴らす, 動かす, 減らす) look the same,
  so the breakdown can't name it. The answer check could trust the plain
  search there (one verb word covering the text): not done.
- まったく shown as the く adverb (debatable).

Casual text (`data/grammar-casual.txt`, 100 Tatoeba sentences outside the
Tanaka corpus, `draw_casual.py` seed 2212): on first contact (2026-12-22)
found 94.9%, right 95.6%, 22 missed, 19 noise. Once fixed on, it is tuned:
draw a new seed for an honest number. Fixed the same day (5 missed, 2 noise
left; all gold sets 424 → 399 noise, 234 → 210 missed; corpus unchanged):
- これって, 走れって (the deinflector undoes no potential or volitional before
  っ), 学んだの (`copula_on_verb`), 行かなきゃ (なきゃ → ない), ちまう.
- `keep.rs`: やら of やらなければ (`negative_stem`), しなくても and
  どうやっても (`even_if`), けっ|こう (`is_word`). たら shows inside てみたら.
- `rules/casual.rs`: 買うの忘れた, 私がカナダ人だって分かった, しまった！
- で between a な adjective and an adjective is te-form-sequence (素直で
  明るい); でない is a form of です.
- 分かった was 分かつ "to divide": equal ways now take the `ichi1` verb first
  (`everyday_first`), among the same conjugation only.

Second draw (`data/grammar-casual2.txt`, seed 2312), first contact after
those fixes: found 97.6%, right 98.0%, 11 missed, 9 noise (the honest
number; the marks were judged from the analyzer's own output). Fixed on it
since: てしまう, ておく, てみる inside a passive or causative (殴られてしまう,
`endings.rs`), と of とは思わない, どうでもいい, 飛ぶような, いらいらさせる,
揃っていないか. Left there: こと "thing" shown as koto-nominalizer, 他のを,
ことってあった, 妙に before a noun, よって云った.

Third draw (`data/grammar-casual3.txt`, seed 2412, 2026-12-29), the first one
marked before seeing the output (mark blind, compare, then correct only the
marks' own slips: do the next sets so too). First contact: found 97.9%, right
96.8%, 9 missed, 14 noise; tuned on since the same day (99.1 / 98.4). The errors: 間違ってた|って read as たって "even if";
見たがっている split 見た|がっている; てしまい、 read as し and まい; なかなか before
a positive; てくれ as てくる (every one, in all sets); やってやる across
どうやってやる; a request's bare て (教えて。); ガイジン split by `split_phrases`.
Left: じゃ after an amount, 悪くって, 気味が悪い as 〜気味, みたいだけど.

Still open: 行っちまえ is one word, its てしまう not found; だって needs a が
before it (日本人だって知ってた shows nothing); じゃ of ノンアルじゃ、; でも
of 日本でも、; 連絡するようにね; 見てろってのか.

Answer check (`Analyzer::check_answer`, `answer_vs_breakdown.rs`):
- Own examples still missed: 楽しかったです (i-adjective-forms), ５００００円
  もした (number-mo; both missed by the plain search too), and the
  segmentation issues above (noka, question-ka, nao, shi,
  causative-passive).
- The extension runs the same check since 2026-12-22: `grammar-wasm` links
  sentence-core and JMdict (its misses on the own examples are the native
  ones).
- `ANSWER_SENTENCES` on 200 corpus sentences: the plain search accepts
  ~1300 points the breakdown doesn't find (nearly all wrong); the first
  hybrid 148, about half right; the hybrid trusting the plain search
  inside phrases and longer points 639 (one-char keys: か of かもしれない,
  は of ことは), then 249 with one-char keys only at a phrase's end and
  not inside a longer point (about half right; mi-suffix on 頼み,
  ni-nai-repeat, you-ga among the wrong). Own examples 4682 of 4691: the
  one-char limit lost 机の上に (に of 上に) and 法律上は.

## Next: answer-check precision plan

Started 2026-11-20, to do next session. Hand-judged on 30 fresh corpus
sentences (not used in tuning; `~/.cache/yomeru-sentence/answer-judge/`:
`fresh30.txt`, `fresh30-en.txt`, `judge.txt` with each accepted point per
sentence, B = both checks, N = new only, P = plain only; `ans200.txt` is
the tuning set, keep it out of judging):

| | accepts | right |
|---|---|---|
| plain search | 305 | ~41% |
| `check_answer` | 171 | 74% |
| of which the breakdown's own | 127 | 91% |
| of which plain-search fallback | 44 | 25% |

Steps, each measured with `own_examples` (now 4682 of 4691) and the 30
sentences (`ALL=1 ANSWER_SENTENCES=…/fresh30.txt corpus_accepts`, then
re-judge only what changed); keep a step when wrong accepts drop and own
examples lose little:

Done 2026-11-20 (fresh 30: plain-search accepts 44 → 37, 14 wrong gone,
3 right gained; own examples still 4682):
1. Slot patterns (に〜ない) trusted only when the first piece of a key
   ends a point the breakdown found or sits in a phrase; never for a
   template whose forms are all whole (ni-nai-repeat). Lost: 寄せては返し
   (te-wa-te-wa: 寄せては返す read as one word).
2. A one-char kana key that is a word of its own inside a longer point,
   for a point with no `after` (を of ことを, に of 前に). Kanji keys
   left out: 中 of 庭の中を read as "throughout".
3. Phrase pieces: a key at a phrase's start only when it ends the
   phrase or is its dictionary form (では of ではない, どう of どうしても
   out; 行きつ戻りつ in); a one-char key at its end not for an `amount`
   point (number-wa of には). Stricter tries lost か of 何ですか, と of
   になると.

Still to do:
4. **Done (2026-11-20).** 3+ char patterns inside other words: ものではない read as
   ものだから / もの "because", としている as として, をもて遊ぶ as をもって,
   ませんでした as んだった / たった. `check.rs` `on_edges` with
   `GrammarDict::key_spans`: not cut short by a longer point found from
   the same char, ending on a word edge (or 1 char into the next word,
   2 into a function word, or inside the word it starts), starting on
   one unless after a stem (not on a verb's ん). Both edges strictly
   lost 52 own examples (ていった, うれしそうだった, おかげだった).
   Fresh 30: plain-only accepts 37 → 26 (the 11 removed all wrong); 200
   tuning sentences 249 → 223; own examples 4681 (lost やらせてくれますか:
   a causative point covers せてくれます).
5. **Breakdown errors**, partly done: てくれた no longer 来る's
   potential (`segment::conjugates`), reru-dake no longer on every
   potential (its check is its pattern now), a one-kanji point after a
   number is its counter (時 of ８時; not for an `amount` point or a
   "Number + …" formation: 代 of ５０代), だ of 泳いだ isn't the copula
   (い is a sound change too), kakeru inside a whole word only when its
   first sense's gloss says so (`inside_glosses`: 食べかける yes,
   出かける / 見かける / 話しかける no). Still open: は私が as は〜が
   across a relative clause.
   Was (12, also in the Sentence tab): 時 of ８時 as とき
   (after a number: `after`?), potential + reru-dake offered with passive
   on られた and on てくれた (くれる read as 来る's potential), 出かける as
   かける "half-done", ぐるりと / と言われた as と "and", は私が as
   は〜が across a relative clause. These go through the normal workflow
   above (score.sh, compare.sh).
6. **Done (2026-12-22).** たち/ら inside 彼ら, 私達: `inside_glosses` on
   tachi ("=we", "=them": a leading `=` is the whole gloss), which the check
   now reads for whole words; これら, 友達 stay out. The breakdown is
   unchanged (it needs `suffix`). With it, in the check: an affix only at its
   word's edge (げ not in 曲げない; before に, する or a kanji noun too), and
   ていた no longer undone to ていく.
   Own examples 5911 of 5931, as before; accepts the breakdown doesn't find:
   200 tuning sentences 248 → 230 (5 right ones added), fresh 30 34 → 33
   (3 added).

30 new sentences (seed 20261222, `fresh30b*.txt` in answer-judge), judged by
Claude: ~83% of accepts right before these fixes, ~86% after (they were
used for the fixes, so draw new ones next time); the breakdown's own ~97%, the
fallback ~14 of 33. Left in the fallback: と / って out of と違って,
にとって; こそあど on そう and はるか; する of 頑として.
The 200-sentence report takes ~10 CPU-minutes: split the file and run the
parts at once.
