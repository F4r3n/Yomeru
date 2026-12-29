"""The words MeCab (IPADIC) and Sudachi (core, mode C) read in each line of
SENTENCES, as `line start len dictionary-form normalized-form pos` rows (tabs),
to OUT/mecab.tsv and OUT/sudachi.tsv. Run by compare-analyzers.sh.
Usage: analyzers.py SENTENCES OUT"""
import subprocess
import sys

from sudachipy import dictionary, tokenizer

lines = open(sys.argv[1], encoding="utf-8").read().splitlines()
out = sys.argv[2]

fmt = r"%m\t%f[6]\t%f[0]\n"
run = subprocess.run(
    ["mecab", "-b", "1000000", "-F", fmt, "-U", r"%m\t%m\t%f[0]\n", "-E", r"EOS\n"],
    input="\n".join(lines) + "\n", capture_output=True, encoding="utf-8", check=True)
with open(f"{out}/mecab.tsv", "w", encoding="utf-8") as f:
    n = at = 0
    for row in run.stdout.splitlines():
        if row == "EOS":
            n, at = n + 1, 0
            continue
        word, base, pos = row.split("\t")
        start = lines[n].index(word, at)
        at = start + len(word)
        base = word if base == "*" else base
        print(n, start, len(word), base, base, pos, sep="\t", file=f)
assert n == len(lines), (n, len(lines))

sudachi = dictionary.Dictionary(dict="core").create()
with open(f"{out}/sudachi.tsv", "w", encoding="utf-8") as f:
    for n, line in enumerate(lines):
        for m in sudachi.tokenize(line, tokenizer.Tokenizer.SplitMode.C):
            row = (n, m.begin(), m.end() - m.begin(), m.dictionary_form(),
                   m.normalized_form(), m.part_of_speech()[0])
            if "\t" not in m.surface():
                print(*row, sep="\t", file=f)
