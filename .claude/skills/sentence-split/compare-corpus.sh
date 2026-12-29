#!/bin/bash
# What moved between two corpus.sh runs: the grammar points gained (+) and
# lost (-), counted, with N sentences each, then the words split otherwise.
# Usage: compare-corpus.sh OLD_TAG NEW_TAG [N]
set -e
usage="usage: compare-corpus.sh OLD_TAG NEW_TAG [N]"
c=$HOME/.cache/yomeru-sentence
gawk -v examples="${3:-14}" '
  BEGIN { split("", resplit) }
  FNR == 1 { run++ }

  # A sentence, then its words and points, indented.
  !/^  / { sentence = $0; next }

  /^  words:/ {
    if (run == 1) { words[sentence] = $0; next }
    if (sentence in words && words[sentence] != $0) resplit[sentence] = $0
  }

  /^  grammar:/ {
    sub(/^  grammar: /, "")
    sub(/ +(Text|Slots|Conjugation|Read) /, " ")
    moved[$0][sentence] += run == 1 ? -1 : 1
  }

  END {
    for (point in moved)
      for (sentence in moved[point]) {
        by = moved[point][sentence]
        if (!by) continue
        change = (by > 0 ? "+ " : "- ") point
        count[change] += by > 0 ? by : -by
        if (++shown[change] <= examples) list[change] = list[change] "     " sentence "\n"
      }
    PROCINFO["sorted_in"] = "@val_num_desc"
    for (change in count) print count[change] "\t" change "\n" list[change]
    print "== words split otherwise: " length(resplit) " sentences"
    for (sentence in resplit) print words[sentence] "\n" resplit[sentence] "\n"
  }' "$c/corpus-${1:?$usage}.out" "$c/corpus-${2:?$usage}.out"
