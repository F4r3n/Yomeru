#!/bin/sh
# Corpus scores of the segmenter (on the held-out tenth the shipped weights
# never trained on) and the grammar breakdown (grammar.toml's examples, then
# data/grammar-real.txt, then the held-out data/grammar-fresh*.txt). SEG_HAND=1 in the environment scores the hand costs
# alone.
# Usage: score.sh TAG [SEG_COSTS]  → reports in ~/.cache/yomeru-sentence/{seg,entry,gram,real}-TAG.tsv
set -e
tag=${1:?usage: score.sh TAG [costs]}
c=$HOME/.cache/yomeru-sentence
cd "$(dirname "$0")/../../.."
[ -f "$c/jmdict-full.bin" ] || { echo "no $c/jmdict-full.bin: run setup.sh"; exit 1; }
JMDICT_BIN=$c/jmdict-full.bin SEG_SPLIT=test SEG_COSTS=${2:-} SEG_REPORT=$c/seg-$tag.tsv \
  cargo test -q --release -p jmdict-core --test segmentation segmentation_against_the_corpus -- --ignored --nocapture 2>&1 \
  | grep -iE "f1|exact|boundar|panicked|^error" | head -6
JMDICT_BIN=$c/jmdict-full.bin SEG_SPLIT=test SEG_ENTRY_REPORT=$c/entry-$tag.tsv \
  cargo test -q --release -p jmdict-core --test segmentation implausible_entries -- --ignored --nocapture 2>&1 \
  | grep -E "implausible words|panicked|^error"
JMDICT_BIN=$c/jmdict-full.bin GRAMMAR_REPORT=$c/gram-$tag.tsv \
  cargo test -q --release -p sentence-core --test grammar_breakdown grammar_found -- --ignored --nocapture 2>&1 \
  | grep -E "^all|^conventions|other matches per|panicked|^error"
JMDICT_BIN=$c/jmdict-full.bin GRAMMAR_REAL_REPORT=$c/real-$tag.tsv \
  cargo test -q --release -p sentence-core --test grammar_real grammar_on_real_sentences -- --ignored --nocapture 2>&1 \
  | grep -E "sentences|matches:|panicked|^error"
for f in casual casual2 fresh fresh2 fresh3 fresh4 fresh5 fresh6 fresh7 fresh8 fresh9 fresh10 fresh11 fresh12 fresh13 news news2 news3 news4 news5 news6 news7 news8 news9 news10 news11 news12 news13 news14; do
JMDICT_BIN=$c/jmdict-full.bin GRAMMAR_REAL_FILE=$PWD/data/grammar-$f.txt GRAMMAR_REAL_REPORT=$c/$f-$tag.tsv \
  cargo test -q --release -p sentence-core --test grammar_real grammar_on_real_sentences -- --ignored --nocapture 2>&1 \
  | grep -E "sentences|matches:|panicked|^error" | sed "s/^/$f: /"
done
