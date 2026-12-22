"""Draw a held-out casual set from Tatoeba's Japanese export.

python3 -I .claude/skills/sentence-split/draw_casual.py EXPORT.tsv.bz2 OUT.tsv SEED [N=100] [REPO=.]
(EXPORT: https://downloads.tatoeba.org/exports/per_language/jpn/jpn_sentences_detailed.tsv.bz2)

- Leaves out every sentence of examples.utf (the Tanaka corpus, which the
  split's weights and the older sets come from), of data/grammar*.txt and of
  grammar.toml, by id and by text.
- Keeps casual ones: a broad casual marker (an ending, a contraction, a
  pronoun) and no です / ます.
- At most 5 sentences per contributor; near-duplicates (the same first or
  last 6 chars) once.
"""
import bz2, glob, os, random, re, sys

export, out, seed = sys.argv[1], sys.argv[2], int(sys.argv[3])
n = int(sys.argv[4]) if len(sys.argv) > 4 else 100
repo = sys.argv[5] if len(sys.argv) > 5 else '.'
MARK = re.compile(
    r'(?:俺|おれ|お前|おまえ|あんた|あたし|うち[はらの]|僕|やつ|奴)'
    r'|(?:て|で)(?:る|た|ない)(?![めち])|(?:と|ど)(?:く|い[てた])|ちゃ|じゃ[んなうっ]|(?:な|け)きゃ'
    r'|って|んだ|(?:だ|る|た|い)(?:よ|ね|な|ぞ|ぜ|さ|わ|の)[。！？!?…]|っけ|もん[。！？]'
    r'|かな[。！？あぁ]|だろ[。！？]|でしょ[。！？]|けど|すげ|やば|めっちゃ|超')
POLITE = re.compile(r'です|ます|ました|ません|ましょ|ございま|ください')
used = ''
for f in glob.glob(os.path.join(repo, 'data/grammar*')):
    if os.path.isfile(f):
        used += open(f, encoding='utf-8').read()
used_ids = set(re.findall(r'\d+', used))
used = re.sub(r'[{}]', '', used)
tanaka_ids, tanaka = set(), set()
for line in open(os.path.join(repo, 'examples.utf'), encoding='utf-8', errors='ignore'):
    if line.startswith('A: '):
        body, _, ids = line[3:].partition('#ID=')
        tanaka.add(body.split('\t')[0])
        tanaka_ids.update(re.findall(r'\d+', ids))
pool = []
for line in bz2.open(export, 'rt', encoding='utf-8'):
    c = line.rstrip('\n').split('\t')
    if len(c) < 4:
        continue
    i, text, user = c[0], c[2].strip(), c[3]
    if (6 <= len(text) <= 45 and i not in tanaka_ids and i not in used_ids and text not in tanaka
            and text not in used and user not in ('', '\\N') and '\t' not in text
            and text[-1] in '。！？!?…」' and not re.search(r'[A-Za-z]', text)
            and not POLITE.search(text) and MARK.search(text)):
        pool.append((i, text, user))
random.Random(seed).shuffle(pool)
got, by, seen = [], {}, set()
for i, text, user in pool:
    if by.get(user, 0) >= 5 or text[:6] in seen or text[-7:] in seen:
        continue
    by[user] = by.get(user, 0) + 1
    seen.update((text[:6], text[-7:]))
    got.append((i, text))
    if len(got) == n:
        break
with open(out, 'w', encoding='utf-8') as f:
    f.writelines(f'{i}\t{t}\n' for i, t in got)
print(f'{len(pool)} casual candidates, {len(got)} drawn from {len(by)} contributors')
