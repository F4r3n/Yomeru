#!/bin/sh
# The breakdown (words + grammar points) of every sentence of a text file,
# worked out on every core.
# Usage: split.sh FILE   (sentences end at 。！？ or a newline)
set -e
f=${1:?usage: split.sh FILE}
c=$HOME/.cache/yomeru-sentence
f=$(realpath "$f")
cd "$(dirname "$0")/../../.."
[ -f "$c/jmdict-full.bin" ] || { echo "no $c/jmdict-full.bin: run setup.sh"; exit 1; }
JMDICT_BIN=$c/jmdict-full.bin BREAKDOWN_FILE="$f" \
  cargo test -q --profile measure -p sentence-core --test grammar_breakdown breakdown_of -- --ignored --nocapture 2>&1 \
  | grep -vE "^running|^test |^$|test result"
