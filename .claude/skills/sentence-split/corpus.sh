#!/bin/bash
# The breakdown of the corpus' held-out tenth (~15000 Tanaka sentences), kept
# to be compared (compare-corpus.sh).
# Usage: corpus.sh TAG   → ~/.cache/yomeru-sentence/corpus-TAG.out
set -e
tag=${1:?usage: corpus.sh TAG}
c=$HOME/.cache/yomeru-sentence
[ -f "$c/corpus.txt" ] || { echo "no $c/corpus.txt: run setup.sh"; exit 1; }
"$(dirname "$0")/split.sh" "$c/corpus.txt" > "$c/corpus-$tag.out"
