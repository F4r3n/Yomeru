#!/bin/sh
# Prepares what the reports read, once: the full dictionary
# (jmdict-types/full), and the corpus tenth the split never trained on.
set -e
c=$HOME/.cache/yomeru-sentence
mkdir -p "$c"
cd "$(dirname "$0")/../../.."
[ -f JMdict_e ] || cargo xtask download-dict
[ -f examples.utf ] || cargo xtask download-examples
cargo run -q --release -p jmdict-build --features full -- --input JMdict_e --output "$c/jmdict-full.bin"
ls -la "$c/jmdict-full.bin"
awk '/^A: / && i++ % 10 == 0 {sub(/^A: /, ""); sub(/\t.*/, ""); print}' examples.utf > "$c/corpus.txt"
