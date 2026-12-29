#!/bin/bash
# What the working copy changes in the breakdown of the corpus' held-out
# tenth (~15000 Tanaka sentences), against a commit: the grammar points
# gained (+) and lost (-), counted, with sentences, then the word splits.
# Each breakdown is kept under a hash of the code and data that made it, so
# a commit already measured, before or after it was made, isn't run again.
# Usage: corpus.sh [COMMIT] [N]   (COMMIT: main by default; N sentences shown)
set -e
c=$HOME/.cache/yomeru-sentence
skill=$(cd "$(dirname "$0")" && pwd)
cd "$skill/../../.."
[ -f "$c/jmdict-full.bin" ] || { echo "no $c/jmdict-full.bin: run setup.sh"; exit 1; }
rev=$(git rev-parse --verify "${1:-main}^{commit}")
n=${2:-14}
keep=$c/breakdowns
mkdir -p "$keep"

corpus=$keep/corpus.txt
if [ ! -s "$corpus" ]; then
  awk '/^A: /{if (i++ % 10 == 0) {sub(/^A: /, ""); sub(/\t.*/, ""); print}}' examples.utf > "$corpus.new"
  mv "$corpus.new" "$corpus"
fi

# What a breakdown depends on. The tests that print it are always the
# working copy's, for an older commit too.
code=(Cargo.lock data/grammar.toml crates/{japanese-utils,jmdict-types,deinflect,jmdict-core,grammar-core,sentence-core})
printer=(crates/sentence-core/tests/grammar_breakdown.rs crates/sentence-core/tests/common/mod.rs)
skip='/(tests|benches)/'
same=$(cat "${printer[@]}" "$corpus" | sha256sum; stat -Lc '%s %Y' "$c/jmdict-full.bin")
key() { { sort; echo "$same"; } | sha256sum | cut -c1-16; }
now=$(git ls-files -co --exclude-standard -- "${code[@]}" | grep -vE "$skip" \
  | while read -r f; do [ ! -f "$f" ] || echo "$f"; done > "$keep/files"
  paste -d' ' <(git hash-object --stdin-paths < "$keep/files") "$keep/files" | key)
then=$(git ls-tree -r --format='%(objectname) %(path)' "$rev" -- "${code[@]}" | grep -vE "$skip" | key)

breakdown() { # FOLDER KEY
  [ ! -s "$keep/$2.out" ] || return 0
  (cd "$1" && cargo test -q --release -p sentence-core --test grammar_breakdown --no-run)
  (cd "$1" && JMDICT_BIN=$c/jmdict-full.bin BREAKDOWN_FILE=$corpus \
    cargo test -q --release -p sentence-core --test grammar_breakdown breakdown_of -- --ignored --nocapture) \
    > "$keep/$2.log" 2>&1 || { tail -20 "$keep/$2.log"; exit 1; }
  grep -vE "^running|^test |^$|test result" "$keep/$2.log" > "$keep/$2.new"
  rm "$keep/$2.log"
  mv "$keep/$2.new" "$keep/$2.out"
}

breakdown . "$now"
if [ ! -s "$keep/$then.out" ]; then
  echo "no breakdown kept for ${rev:0:8}: building it" >&2
  # One checkout for every old commit, with its own target: only the files
  # that differ are written, so only their crates are built again.
  src=$(mktemp -d)
  trap 'rm -rf "$src"' EXIT
  git archive "$rev" | tar x -C "$src"
  cp "${printer[@]:0:1}" "$src/crates/sentence-core/tests/"
  mkdir -p "$src/crates/sentence-core/tests/common" "$keep/base"
  cp "${printer[@]:1:1}" "$src/crates/sentence-core/tests/common/"
  rsync -rlpc --delete --exclude=/target "$src/" "$keep/base/"
  breakdown "$keep/base" "$then"
fi

awk -v n="$n" '
  FNR == 1 { file++ }
  !/^  / { s = $0; next }
  /^  words:/ { sub(/^  words: */, ""); if (file == 1) old[s] = $0; else if ((s in old) && old[s] != $0 && !told[s]++) split_[++moved] = "  - " old[s] "\n  + " $0; next }
  /^  grammar:/ {
    sub(/^  grammar: /, ""); sub(/ +(Text|Slots|Conjugation|Read) /, " ")
    k = s "\t" $0; if (!(k in d)) order[++keys] = k
    d[k] += file == 1 ? -1 : 1
  }
  END {
    for (i = 1; i <= keys; i++) {
      k = order[i]; if (!d[k]) continue
      split(k, p, "\t"); g = (d[k] > 0 ? "+ " : "- ") p[2]
      count[g] += d[k] > 0 ? d[k] : -d[k]
      if (++shown[g] <= n) lines[g] = lines[g] "     " p[1] "\n"
    }
    cmd = "sort -t\"\t\" -k1,1nr -k2,2 | tr \"\\001\" \"\\n\""
    for (g in count) { l = lines[g]; gsub(/\n/, "\001", l); printf "%d\t%s\001%s\n", count[g], g, l | cmd }
    close(cmd)
    if (!keys) exit 1
    printf "== words split otherwise: %d sentences\n", moved
    for (i = 1; i <= moved; i++) print split_[i] "\n"
  }' "$keep/$then.out" "$keep/$now.out"
