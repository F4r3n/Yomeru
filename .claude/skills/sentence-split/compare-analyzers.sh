#!/bin/bash
# Whether tapping a word gives its dictionary entry: ours against MeCab's and
# Sudachi's, on UD Japanese (see crates/sentence-core/tests/analyzers.rs for
# what counts). Each word's readings go to
# ~/.cache/yomeru-sentence/analyzers/{gsd,pud}/report.tsv. Needs nix; the
# corpora are fetched once.
# Usage: compare-analyzers.sh [gsd|pud]…   (both by default; tune on gsd only)
set -e
c=$HOME/.cache/yomeru-sentence
skill=$(cd "$(dirname "$0")" && pwd)
cd "$skill/../../.."
[ -f "$c/jmdict-full.bin" ] || { echo "no $c/jmdict-full.bin: run setup.sh"; exit 1; }
export JMDICT_BIN=$c/jmdict-full.bin
mkdir -p "$c/ud"
get() { # FILE URL-PATH
  [ -s "$c/ud/$1" ] || { curl -sSfL -o "$c/ud/$1.part" "https://raw.githubusercontent.com/UniversalDependencies/$2" && mv "$c/ud/$1.part" "$c/ud/$1"; }
}
test() {
  cargo test -q --profile measure -p sentence-core --test analyzers against_other_analyzers -- --ignored --nocapture 2>&1 \
    | grep -vE "^running|^test |^$|test result|^\.$"
}
tools=$(nix build --impure --no-link --print-out-paths -f "$skill/analyzers.nix" 2>/dev/null)
for set in "${@:-gsd pud}"; do for corpus in $set; do
  dir=$c/analyzers/$corpus
  mkdir -p "$dir"
  case $corpus in
    gsd) for p in train dev test; do get gsd-$p.conllu UD_Japanese-GSD/master/ja_gsd-ud-$p.conllu; done
         cat "$c"/ud/gsd-{train,dev,test}.conllu > "$dir/gold.conllu" ;;
    pud) get pud.conllu UD_Japanese-PUD/master/ja_pud-ud-test.conllu; cp "$c/ud/pud.conllu" "$dir/gold.conllu" ;;
    *) echo "gsd or pud, not $corpus"; exit 1 ;;
  esac
  export UD_CONLLU=$dir/gold.conllu ANALYZERS_DIR=$dir
  if [ ! -s "$dir/sudachi.tsv" ]; then
    SENTENCES_OUT=$dir/sentences.txt test || true
    PATH=$tools/bin:$PATH "$tools/bin/python3" -I "$skill/analyzers.py" "$dir/sentences.txt" "$dir"
  fi
  echo "== $corpus"
  test
done; done
