# Backlog

Work known and not done yet. Remove an item once it is done.

Doubts about single grammar entries are in
[grammar-open-questions.md](grammar-open-questions.md).

## Sentence breakdown

The analyzer's known misreadings (list started 2026-11-20). Check one still
happens before working on it. The tools and workflow are in the
[sentence-split skill](../.claude/skills/sentence-split/SKILL.md); its answer-check plan has open steps too.

### Segmentation

- **Noun/verb ties**: a kana noun and a verb or adjective at the same node
  cost, and the noun wins: よいのか as 宵 (not 良い). Needs a cost pass,
  measured with `score.sh`. (して as 仕手 was its Noh sense's `uk`: a
  sense with a field no longer waives `kana_for_kanji`.)
- へんですね reads へ|んです|ね (2027-01-02); へんだ, へんな人 are right.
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

### Grammar points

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
  sense tells it (`segment::to_adverb`); `tests/shown_points.rs` holds the
  cases. Still open:
  - を〜とする isn't found before とすると (財団を活動の場とすると見られる:
    it is one word), across 、 (責任を、…影響とした), nor with a long B
    (システムを「ブラックボックス」として: `Slot::max_chars`). About one
    real case each for the first two in the corpora: rare;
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
- それでした "it was that" shows それで "so" over でした; これですむ shows
  ですむ "get by without" (2027-01-02).
- すます as 済ます "to manage" in 漫画なしですますことができない is read as
  する's polite form and shows ます.

### Gold sets

Checked against the breakdown mark by mark on 2027-01-02, about 250 marks
corrected, then 25 more from reading every で and comparing how a phrase is
marked across the sets (twelve で that mean であり, 見込みで、, were marked as
the particle); scores from before don't compare. Many misses are a particle the
breakdown hides under a wrong longer point (を of をもって in 本をもって). What
the two agree on was only sampled. Known and not fixed:

Fifteenth news set (`data/grammar-news15.txt`, drawn 2027-01-02, seed 1515),
marked before seeing the breakdown, the first unseen text after the た, とは,
ことに, でも, とも, で, かかる and に rules. First contact: found 96.5%, right
96.0%, 22 missed, 25 noise; 10 of them were slips of the marks, corrected from
how the older sets mark the same words. With those corrected: 97.3% and 97.2%,
17 missed, 18 noise, against 99.0% and 98.3% on average over news1-14, which
the rules were tuned on. The code from before those rules (e1fdcfe6) gets
97.0% and 97.0% on it, 19 missed, 19 noise: rules made of word lists took the
tuned sets from 339 missed to 221 but barely show on new text. Its errors:
- で closing a clause after a noun (雨期で、) is read as the particle, and a
  place's (駅の間で、) as the て form;
- と: 自殺と見て, 開示せざるを得ないと判断, と分析し opening a sentence, and the
  と of 「…」と「…」、「…」の read as a quote;
- 「…」としながら shows ながら but no とする;
- shown wrongly: 世界で初めて (て初めて), 苦しみながらも (み), 十両入りし (し),
  ことなく (く), 自宅より "from" (より〜のほうが), 上げられる (あげる), メダルを
  日本人として (を〜とする), 行うことで合意 (ことで), 夜遅くにも (く).

ところに "just when" and a place can't always be told apart: 働いているところに
行く shows it, 出かけるところへ友達が来た doesn't.

- でも "in X too" after an event or a place no list holds (調査でも, 学校でも)
  shows でも, not で and も; 日本でも勝てる "even Japan can win" shows で and も;
- 残念なことに, さらに悪いことに are one word in JMdict and show no ことに;
  音楽、ことに (殊に "especially") shows the ことに of feeling;
- ともした is read as one word, and 彼とも "with him too" shows nothing;
- た under a wrong longer point (6 of the misses, 2027-01-02), which goes
  from the noise too once た shows:
  - 許可を得て行った shows ていく: here 行う "carry out", which the spelling can't
    tell from 行く;
  - 後にできた円陣 shows potential-form: できた is read as 後にする's "can", not
    できる "be made";
  - もの "thing": 注文したものだ, 収録したものだった ("used to"), 手に入れたものでは
    なかった ("can't possibly"). Riskiest: 注文したものだ can be "used to
    order"; read references first;
  - すませた is read as する + ます, not 済ませる, so it shows potential-form and
    masu;
- 赤くなりはじめた, 赤くなり始めた show no 始める "begin to": なり is read as the
  particle. The kanji one shows た instead;
- かさ "umbrella" (電車にかさを置き忘れた) shows the さ of 高さ.

To decide:

- どれも is marked どれ and も, どちらも not at all, and no entry covers
  them (いずれも, だれも have one mark for the whole word);
- 化 is marked in some nouns (国交正常化) and not in others (民営化後). Words of
  one kanji and 化 (悪化, 強化) have no mark and show none;
- につきましては is marked に and まして, not ni-tsuite;
- nothing is marked for より "from" (2004年より), とも "both" (２人とも),
  ように思える: no entry covers them.

### Casual text

(`data/grammar-casual.txt`, 100 Tatoeba sentences outside the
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

### Answer check

`Analyzer::check_answer`, `answer_vs_breakdown.rs`:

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
