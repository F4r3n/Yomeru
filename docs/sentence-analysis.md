# Sentence analysis

How Yomeru turns a Japanese sentence into its words and the grammar
points they make up: the Lookup page's **Sentence** tab, and the answer
check of grammar production cards.

The words come from a cost lattice over JMdict, with costs set by hand,
plus weights learned from the Tanaka corpus
that decide where words split. The grammar points
come from Yomeru's own `data/grammar.toml`, matched on those words. Both
are scored against the Tanaka corpus (`examples.utf`) and the examples
of `grammar.toml`.

```
sentence ──► segment (jmdict-core)    words: entry, base form, conjugation, class
               │
               ▼
           split_phrases               と言った → と|言った (phrases kept aside)
               │
               ▼
           Analyzer::analyze           grammar points: text, slots, conjugations
           (sentence-core)
               │
               ├──► Breakdown { words, grammar, phrases }  → Sentence tab
               └──► Analyzer::check_answer                 → production review
```

| Piece | Where |
|---|---|
| Word lattice | `crates/jmdict-core/src/segment.rs` (the flow), `segment/` (`candidates.rs`, `costs.rs`, `nodes.rs`, `lattice.rs` with the decoder, `split.rs`, `names.rs`, `numbers.rs`…) |
| Learned weights (where words split) | `crates/jmdict-core/src/segment/learned.rs` (reading with them), `learned/` (`train.rs`, `weights.rs`), `segment/features.rs`, `crates/jmdict-core/data/segment-weights.bin` |
| Deinflection (conjugated → dictionary form) | `crates/deinflect` |
| Grammar matching | `crates/sentence-core/src/`: `lib.rs` (`analyze`), `phrases.rs` (phrases split into their words), `matchers/` (text, slots, conjugations, word forms), `rules/` (the general rules, listed in the order they run in `rules/mod.rs`; `rules/strays/` for points out of place), `head.rs` (`after` kinds, `inside_glosses`), `text.rs` (the sentence with its words, and where they let a pattern start and end) |
| Answer check | `crates/sentence-core/src/check/` |
| Grammar data and its per-point flags | `data/grammar.toml`, `crates/grammar-core/src/types.rs` |
| Server endpoint | `POST /api/sentence-breakdown` (`server/src/api/lookup.rs`) |
| Offline (Android) | `app/core/src/native/dict.rs` |
| UI | `app/shared/src/routes/sentence.rs` |

## 1. Words: the lattice (`segment.rs`)

### Why a lattice

If you always take the longest word at each point, you get errors like
がある → があ|る, or はい (yes) where は|い was meant. The lattice weighs
whole paths instead, so two common words can beat one rare word plus a
leftover kana. This is how MeCab works, except that our costs come from
what JMdict knows (part of speech, frequency tags, kana or kanji
spelling). MeCab trains its costs on a corpus.

### Candidates

At each char that can hold a word (kanji, kana, 々, ヶ…), `candidates`
lists every word that could start there, up to `MAX_WORD_CHARS` (20):

- every prefix found in the FST as written;
- every deinflected form of each prefix (`deinflect`: 食べさせられた →
  食べる with causative + passive + past), kept only when the entry can
  really take that form (`conjugates`, `verb_fits`): a godan verb only
  in its own row, so はない isn't 張る; an ichidan verb never with っ/り/ん;
  a noun is never "conjugated";
- forms the deinflector doesn't give (`extra_forms`): the bare ます-stem
  (知り → 知る), the negatives ん (泣かん) and ねば (書かねば), and the stem
  of a conjugated verb that clauses end on (言われ、);
- for text no word covers, one char, or a whole katakana run read as a
  single unknown name or loanword;
- 2 to 4 kanji no word covers before an honorific (さん, 様, 君, 先生…),
  read as one name (田中さん), unless a common word of two kanji or more
  opens them (午後|田中さん).

A candidate gets one node per class its senses have (`Class`: particle,
noun, verb, auxiliary, suffix…). The class is what the next word connects
to.

Of two nodes that cost the same, the first is read. A kanji spelling's
entries come in JMdict order, but those it is a common headword of first
(`spelling_place`): 本 (ichi1 in both) is ほん, not もと, whose headword is
元. An untagged spelling keeps JMdict order (香 stays かおり, not the shogi
piece きょう). The popup's `lookup` breaks its ties the same way.

Punctuation, digits and Latin letters end words. They aren't listed as
words, but they reset the lattice state: past punctuation is the start of
a clause, and past digits is `AFTER_NUMBER` (counters attach there as they
would after a noun).

### Costs

Each path costs the sum of its node costs plus the connection costs
between neighbouring nodes. Lower wins. Everything is in `Costs`, and
`Costs::default()` holds the tuned values.

**Node costs** (set in `push_nodes`):

| Cost | What it penalises |
|---|---|
| `word` | every word, so fewer and longer words win unless they are rarer |
| `no_freq` / `some_freq` | the spelling read has no frequency tag, or only a low one (nf graded 1–48) |
| `later_sense` | the class comes from a later sense (歯 is は's later reading) |
| `kana_for_kanji` | kana read as a word usually written in kanji (は as 歯) |
| `conjugated_kana` | on top of it, that word conjugated (さっそう as 察す's form, not 颯爽) |
| `lone_kana` | a lone kana that isn't a particle, auxiliary or affix |
| `unknown_char` / `unknown_katakana` / `unknown_name` | text no word covers |
| `expression` / `phrase` | an expression; a kanji+particle phrase (と言う, 雨が降る) costs more |
| `kana_mismatch` | matched only because the index folds kana (があ for ガー) |
| `extra_form` | a verb form only the lattice reads (休み the stem vs 休み the noun) |
| `mid_imperative` | an imperative that doesn't end its sentence |
| `function_freq_percent` | one-kana particles and auxiliaries pay only this share of the frequency cost, because JMdict tags few of them |

**Connection costs** (`Costs::connection`, by the previous node's class):

| Cost | When |
|---|---|
| `clause_open` | a clause opens on a particle, auxiliary or suffix |
| `mid_conjunction` | a conjunction or interjection inside a clause (では after a noun is で\|は) |
| `particle_particle` | two particles in a row (の after a particle is free: などの, での) |
| `after_interjection` | a word right after an interjection with no punctuation between |
| `noun_noun` | two nouns side by side (often one compound read as two), or a noun before a verb expression that opens on a kanji word (拠点とする) |
| `stray_affix` | a suffix not after a noun, or a prefix not before one |
| `particle_head` | a kana content word starting with a particle's kana right after a noun or particle (は\|どう read as 波動) |

A する noun read together with its する leaves the `Verb` state, not
`Noun`: アクセスできない|とき is a verb's とき.

The search itself is Viterbi over `(position, state)`, where the state is
the previous word's class, `START` or `AFTER_NUMBER`. Backtracking from
the cheapest state at the end gives the words.

### Learned weights (`segment/learned.rs`)

`segment()` adds learned weights to the hand costs. The weights come
from an averaged structured perceptron (Collins 2002) over the same
lattice, with Kudo et al. 2004's features: class bigrams, and particles,
auxiliaries, affixes and kana expressions as words of their own. It is
trained on the corpus boundaries we trust and leaves convention-only
spans free (partial annotation, as in Neubig et al. 2011). The weights
start at 0, so an empty model reads exactly as `segment_with`.

One decoder (`Lattice::decode`) reads both ways. At the hand costs it
keeps one path per class at each position; with weights, one per function
word too, which the pair features read. A sentence takes three decodes:

1. the hand costs alone, whose particles before a kanji the model may not
   merge into a longer word;
2. with the weights, for where words split;
3. the hand costs again, held to those boundaries, for each word's entry
   and class (なる a verb, not an auxiliary): the corpus only says where
   words split, so the model says only that.

`segment_with` is the hand costs alone; `split_phrase` and
`sentence-core`'s expression split use it. The weights (about 23k, 280
KB) are retrained by `tests/segmentation.rs`'s `train_segmenter`
(feature `train`) whenever the costs or the lattice change.

On the held-out tenth of the corpus, with conventions aside, the learned
split scores word F1 97.3 against 96.3 for the hand costs, and 89.5% of
sentences split exactly against 85.1%.

### The `Word` it returns

| Field | Meaning |
|---|---|
| `start`, `len` | position in chars |
| `entry` | the JMdict entry, or `None` for unknown text |
| `base` | dictionary form looked up (食べる) |
| `reasons` | conjugation, as a `deinflect::Reasons` bitset |
| `class` | the coarse class the path read it as |
| `stem` | chars shared with `base` before the conjugated ending (食べ\|させられた → 2) |
| `attach` | where grammar may attach: the stem plus a godan verb's row kana (飲み\|たい), or a する noun's し (勉強し\|ました) |
| `phrase` | a JMdict expression that is really a phrase of words (と言う, 雨が降る) |

### Phrases

JMdict lists some phrases whole (と言う, 雨が降る, 家を出る). The lattice
keeps them whole, because the corpus is inconsistent about splitting them
and no single cost fits both ways (`phrase` past about 800 is a cliff).
For display, `sentence-core` splits them with `segment::split_phrase`
(雨|が|降って), reading the text that follows so the last word keeps its
conjugation (気が|して, not the particle して). The whole expression
stays in `Breakdown::phrases`, so the learner can still open its entry.

The learned split keeps some kana expressions whole the way the corpus
does (のせいで, やってみろ, 久しぶりに), which would hide the grammar
inside them. A word whose dictionary form is several words (a JMdict
expression, or one the hand costs split) shows the hand costs' words
inside it the same way: の|せい|で, with のせいで kept as a phrase.

An expression both readings keep whole (早ければ早いほどいい) is split
with `segment::split_expression`, which reads it with expressions made
dear: 早ければ|早い|ほど|いい, so ば〜ほど is found. It is kept only when
the expression isn't a point itself (によると, ですか, こういった as
こういう), one of its words is conjugated, each word is a likely reading
where it stands (not で as 出る's stem in でないと), and a point read on
the expression alone crosses its words (`Analyzer::expression_words`).
Most expressions stay whole: their grammar is the expression.

## 2. Grammar points (`sentence-core`)

`Analyzer::new(&GrammarDict)` indexes the dictionary once: its slot
patterns, its conjugation points (`check = Inflection`), and the points
read off a word's form (`reads`). `Analyzer::analyze(sentence)` returns
a `Breakdown`.

Grammar is matched **on the words, not on the raw text**. A pattern
can't start or end in the middle of a word, so the ら of 彼ら isn't たち's
ら. `Text` records, for each char, where a match may start or end:

- word edges;
- inside a conjugated word's ending (食べ|て|も, 行か|なければ, 来れ|ば);
- inside a compound whose two sides are both dictionary words
  (泳ぎ|方, 科学|的, 乗り|込んだ, `soft_edges`). A pattern may start
  *or* end there, not both;
- a volitional's row kana (習|おう, so おうと思う can start there).

### Three kinds of match (`MatchKind`)

1. **Text**: the pattern as written or conjugated (てもいい, がある,
   なければならない). At each point the longest pattern that ends where it
   may is kept, minus those inside a longer one. Patterns are tried up to
   `MAX_PATTERN_CHARS` (24).
2. **Slots**: patterns with `〜` (しか〜ない, たとえ〜ても). Each piece must
   sit on word edges, in order, with 1 to `MAX_SLOT_WORDS` (6) words
   between them, and the last piece may be conjugated. A slot doesn't
   cross 、 unless the point's own examples do (paired points like
   もあれば、…も), and it isn't longer than about twice the longest gap its
   examples show. お〜 / ご〜 are left to the dictionary's own honorific
   match.
3. **Conjugation**: read from the words' deinflection (passive,
   causative, potential…), placed on the ending: 盗ま|れた, 泳|げます.
   A causative-passive shows that one point, not causative and passive
   as well. A causative JMdict lists as its own verb (働かせる) still
   counts.

A fourth source, `reads`, finds points from a word's form: the く adverb
(速く, and 静か|に for a な adjective) and the さ noun (高さ). Points found
this way aren't text-matched too. Their pattern (く) would also match a
verb's ending.

### Filters

The same text can mean several things, so most of `sentence-core` decides
where a point *doesn't* apply. Prefer per-point data in `grammar.toml`
to new code:

| Field | Effect |
|---|---|
| `after` | what the point attaches to (`AFTER_KINDS`: `verb-plain`, `masu-stem`, `suru-noun`, `amount`, `noun-or-demonstrative`, `noun-or-particle`, `predicate`, `adjective-stem`, `te-form`): に行く after 食べ, not after 学校 |
| `ends` | only before the end, punctuation or a sentence-ending particle (の of 行くの？) |
| `continues` | never ends a sentence (にしろ of 雨にしろ、; at the end it is にする's command) |
| `no_suru` | the final に/と is never before する/なる (以上に, ないと) |
| `no_quote` | the final と is never before 言う/思う (there it quotes) |
| `no_particle` | ends a clause, never before a particle (の結果、 vs 試験の結果が) |
| `suffix` / `prefix` | may also end/open a word the dictionary lists whole (新型, 各国) |
| `inside_glosses` | inside a whole word only when its first sense's gloss fits (食べかける "start *ing", not 出かける) |
| `homographs` | spellings shared with other points, shown together |

The general rules in code (each comment in `rules/` and `matchers/` names its example):

- a conjugated verb's sound change (持っ|て, 選ん|だ) opens no point, and its
  て/た alone is only the て-form point, not the copula だ;
- one char inside a word is part of its ending, not a particle (な of
  買わなかった), unless it ends the word (ば of 急げば);
- a one-kanji point that goes after a word (中, 前, 的) isn't the first
  kanji of a longer word (中心部);
- one kanji right after a number is its counter (時 of ８時);
- a verb's stem before its own ます is no point (あり of あります);
- an Inflection point inside a conjugated word is what the word's
  deinflection says, not what its text spells (開催された is passive,
  though れた also spells the potential);
- a command, volitional or potential that is part of a longer
  point's fixed text isn't shown on its own (しろ of 雨にしろ);
- a verb right after を takes it as its object, and a が right after a
  verb or adjective joins two clauses ("but"), so neither opens a slot
  point such as を〜とする or ことは〜が;
- a point inside a longer one is hidden, except ます and the particles
  の, に, は, か where they end it and its pattern doesn't spell them: the
  ます of ています, the か of ですか, but not the に of による
  (`NESTED_SHOWN`; ている, ていた, たい and ば too; never a point inside
  the same point, れば inside ければ). Only a point that is
  itself shown hides a longer one (みたい inside てみたい doesn't hide its
  たい). には, では and にも show their particles (not あさはかにも);
- the く adverb is read only before the verb or adjective it describes:
  not before の, から, a comma or the end (多くの, 古くから, 青白く、),
  nor on a word that is a point of its own (まったく, そのように);
- `unask_invitations`: ませんか after a potential or receiving verb, or
  one nobody chooses (ありませんか), is ます + か, not an invitation;
- the て join is read off the word's form (読んで, 結婚して), on its て
  or で, when the sentence goes on past it (not 待って。, 聞いてよ) and no
  longer point holds it (てあげる);
- a と right before a verb of saying, thinking or naming (言う, 答える,
  呼ぶ, 誓う…, `quotes_at`) is the quote's (`quote = true` points), not
  "and"/"with", "when" or ないと "must" (`no_quote`);
- `time_words`: 頃 after a time is ごろ "around", else ころ "the time
  when" (also ending a whole word: 子供の頃); 間 after an amount is the
  counter かん; 後 after an amount or right after a noun is 〜後 "after"
  (三日後, 卒業後に), not あと "X more"; まだ with a negative later in
  its clause is "not yet", and inside まだ〜ていない it is that point's;
- `drop_strays`: a point starting inside an unconjugated dictionary word
  (さもないと, いくらか, 難しさ, ええと); よ that ends nothing (よくない);
  でも after a question word; ように "so that" after その/この/あの/どの or
  a past verb; an adverb's に (自由に) as a particle; あまり〜ない with no
  negative after it ("too much"); か after a
  question word is "some-" (何枚か); が必要 before とする (必要とする
  "to require"); にして that isn't "only at" is
  にする's (席にしてください); 聞いてよ is the て-form and よ; に応じた
  ending a sentence is the verb; XとYの間 is "between"; がする needs a
  sense noun (音, におい, 気…); と after 」 quotes; のです after a noun is
  の and です; ようと before a verb is "trying to"; no short point stops
  inside an adverb or is half of a doubled one (もし of も|しばしば, すら of
  すらすら, とき of ときどき); and a few more, each
  listed on the function. A dropped point's opening particle (が of
  がした, の of の間に) is shown alone;
- `copula`: そうです opening a sentence is そう + です, not hearsay; で
  after a な adjective before a comma is its て form (内気で、); じゃない
  ending a sentence after an adjective or verb, or before ？, is
  じゃないか (格好いいじゃない);
- spellings that belong to another word are refused while matching
  (`misspelled`): が + できる isn't がする, くれ is never くる's command,
  よかったら / できたら after が aren't "if you like" / "if possible",
  ったら starts a word, てく before れ is てくれ, and the で of ないで
  doesn't open てくれる; てくれ shows its command くれ;
- かも and 何も inside a longer word (あたかも, 何もかも), and こそあど
  inside a conjugated one (あれば), aren't points;
- `ask_not`: ないで ending a sentence (or before ね, よ, くれ) is
  ないでください with ください left out;
- と after もの before a verb of exchanging, comparing or joining
  (ものと交換する, ものと違う) is "with", not the quote;
- `try_to`: とする after a volitional is ようとする (ようとしない when
  negative), と思う after one ようと思う, and とする inside a word (ちょっとした, 必要とする) is the
  word's.

`Breakdown::grammar` is ordered by start, longer first. Each
`GrammarMatch` carries its `entries` (homographs share a match) and its
`pieces`: one piece for text, one per piece for slots, which the UI
highlights.

## 3. The answer check (`check/`)

`Analyzer::check_answer(id, answer, vocab)` tells a production card
whether the typed sentence uses the card's point. It is a help for the
user's own rating, not a grade. It returns a `grammar_core::Verdict`:
`Accepted`, `Close` (a `related` point was used instead), `Other` (the
answer uses other points, named if 2 chars or more), `NotFound`, or
`SelfGraded` (for `check = "self"`).

It is a hybrid:

1. **The breakdown** is trusted first: a point is used if `analyze`
   found it.
2. **The plain search** (`GrammarDict::check_answer`, which scans the raw
   text) is trusted where the breakdown can't see a point:
   - for a pattern of `PLAIN_MIN_CHARS` (3) or more that isn't a verb
     form, if its span sits on the breakdown's word edges (not cut short
     by a longer point, not starting on the ん of 読んだ, not inside
     another word unless `inside_glosses` allow it);
   - inside a phrase JMdict lists whole (暇なとき, 楽しみに待つ), which
     the breakdown keeps as one word;
   - inside a longer point the breakdown shows instead (こと of ことです);
   - for a slot pattern, only when its first piece ends a point found or
     lies in a phrase. Alone, the plain search spans whole clauses.

The extension still uses the plain search alone: bringing the breakdown
there needs sentence-core in a WASM module with both JMdict and
grammar.bin. `DictClient::has_sentence_breakdown` is `false` there, and
the Sentence tab is hidden.

## 4. Where it runs

- **Web**: `POST /api/sentence-breakdown` with `{ "text": … }`, limited
  by `MAX_QUERY_CHARS` and the lookup rate limiter. The `Analyzer` is
  built once (`server/src/dicts.rs`).
- **Android**: the bundled dictionaries, through `LocalDict`
  (`app/core/src/native/dict.rs`).
- Both send `SentenceBreakdown { words, grammar, phrases }`, with each
  word's `reasons` as `deinflect::Reason` names (`past`, `te-form`).
- If grammar.bin is missing or won't load, both still return the words,
  with no grammar.

## 5. Measuring a change

Both crates have ignored "report" tests that print scores rather than
pass/fail. They need a `jmdict-types/full` build of `jmdict.bin`:

```sh
# Segmentation vs the Tanaka corpus's B: lines (word/boundary F1, right entry, exact)
JMDICT_BIN=… cargo test --release -p jmdict-core --test segmentation -- --ignored --nocapture
#   SEG_SPLIT=test                   only the held-out tenth (the weights never saw it)
#   SEG_HAND=1                       the hand costs alone
#   SEG_COSTS=word=900,no_freq=1500  try other costs without editing code
#   SEG_REPORT=path.tsv              write every disagreement

# Retrain the weights (feature train, about 20 min)
JMDICT_BIN=… SEG_MODEL_OUT=m.tsv SEG_WEIGHTS_OUT=crates/jmdict-core/data/segment-weights.bin \
  cargo test --release -p jmdict-core --features train --test segmentation train_segmenter -- --ignored --nocapture

# Grammar vs the {…} mark of every example in grammar.toml
JMDICT_BIN=… cargo test --release -p sentence-core --test grammar_breakdown -- --ignored --nocapture
#   GRAMMAR_REPORT / GRAMMAR_NOISE / GRAMMAR_BEFORE=id,id

# Grammar on real sentences: data/grammar-real.txt, 200 Tatoeba sentences
# with every point marked by hand (recall, and noise against a full gold set)
JMDICT_BIN=… cargo test --release -p sentence-core --test grammar_real -- --ignored --nocapture
#   GRAMMAR_REAL_REPORT=path.tsv    every missed point and wrong match
#   GRAMMAR_REAL_SETS=real,news     data/grammar-<set>.txt of each, all at once

# Answer check: breakdown vs plain search
JMDICT_BIN=… cargo test --release -p sentence-core --test answer_vs_breakdown -- --ignored --nocapture
```

The corpus split is a convention as much as a truth (ですか as one
token, 私{私の}). The scripts in `.claude/skills/sentence-split/`
(`split.sh`, `score.sh`, `compare.sh`, `corpus.sh`,
`compare-corpus.sh`, `at-commit.sh`,
`compare-analyzers.sh`, `probe.sh`) wrap these tests. They
report scores both raw and with those conventions set aside, and diff two
runs. `probe.sh at=文:3` shows the cost of every candidate at a char,
which is the first step when a split goes wrong. That skill also has the
latest scores, the open issues and the steps for fixing a breakdown.

Unit tests with a small fixture dictionary are in
`crates/jmdict-core/src/tests.rs` and `crates/sentence-core/src/tests.rs`.

## 6. Where a fix goes

- **The right word isn't a candidate**: add it in `extra_forms`, or as a
  rule in `crates/deinflect/src/rules.rs`. A deinflect rule applies
  everywhere (popup, grammar lookup), so check it doesn't swallow a
  grammar point (a ざる → ず rule broke ざるを得ない).
- **The wrong path is cheaper**: change a cost. Sweep it first with
  `SEG_COSTS`. Broad conditions break fixed expressions, so exempt
  `Class::Expression`.
- **A point in the wrong place, or missing**: set a flag on that point
  in `grammar.toml` first. A new general rule in `rules/` is a last
  resort; they have broken other points before.
