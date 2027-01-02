#!/bin/bash
# Corpus scores of the segmenter (on the held-out tenth the shipped weights
# never trained on) and the grammar breakdown (grammar.toml's examples, then
# data/grammar-real.txt, then the held-out data/grammar-fresh*.txt and the
# like). SEG_HAND=1 in the environment scores the hand costs alone.
# Usage: score.sh TAG [SEG_COSTS]  → reports in ~/.cache/yomeru-sentence/{seg,entry,gram,real,…}-TAG.tsv
set -e
tag=${1:?usage: score.sh TAG [costs]}
costs=${2:-}
c=$HOME/.cache/yomeru-sentence
cd "$(dirname "$0")/../../.."
[ -f "$c/jmdict-full.bin" ] || { echo "no $c/jmdict-full.bin: run setup.sh"; exit 1; }
export JMDICT_BIN=$c/jmdict-full.bin
sets=real,casual,casual2,casual3,$(printf 'fresh%s,' '' {2..13})$(printf 'news%s,' '' {2..15})
sets=${sets%,}

# Built first: the four parts then only run, side by side.
cargo test -q --profile measure -p jmdict-core --test segmentation --no-run
cargo test -q --profile measure -p sentence-core --test grammar_breakdown --test grammar_real --no-run

report() { # CRATE TEST-FILE TEST
  cargo test -q --profile measure -p "$1" --test "$2" "$3" -- --ignored --nocapture 2>&1
}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
SEG_SPLIT=test SEG_COSTS=$costs SEG_REPORT=$c/seg-$tag.tsv \
  report jmdict-core segmentation segmentation_against_the_corpus > "$out/seg" &
seg=$!
SEG_SPLIT=test SEG_ENTRY_REPORT=$c/entry-$tag.tsv \
  report jmdict-core segmentation implausible_entries > "$out/entry" &
entry=$!
GRAMMAR_REPORT=$c/gram-$tag.tsv \
  report sentence-core grammar_breakdown grammar_found > "$out/gram" &
gram=$!
GRAMMAR_REAL_SETS=$sets GRAMMAR_REAL_REPORT="$c/{}-$tag.tsv" \
  report sentence-core grammar_real grammar_on_real_sentences > "$out/real" &
real=$!

failed=
check() { # NAME PID
  wait "$2" || { failed=1; echo "$1 failed:"; tail -20 "$out/$1"; : > "$out/$1"; }
}
check seg $seg
check entry $entry
check gram $gram
check real $real
grep -iE "f1|exact|boundar" "$out/seg" | head -6 || true
grep "implausible words" "$out/entry" || true
grep -E "^all|^conventions|other matches per" "$out/gram" || true
grep -E " sentences, | matches:" "$out/real" | sed 's/^real: //' || true
[ -z "$failed" ]
