"""Draw a held-out news set from Japanese Wikinews.

python3 -I .claude/skills/sentence-split/draw_news.py OUT_DIR SEED [N=100] [REPO=.]
(OUT_DIR: a new, empty directory outside the repo: the texts are untrusted.)

- Excludes only the articles a sentence was already taken from (the page ids
  in data/grammar-news*.txt: id // 100 for the old two-digit ids, // 1000
  for the three-digit ones), not every article ever fetched.
- Reads each article's whole text, not just its opening.
- Takes at most 2 sentences per article, from different paragraphs.
- Writes OUT_DIR/arts.json (fetched texts) and OUT_DIR/sample.tsv
  (id = page id * 1000 + the sentence's place in the article).
"""
import json, random, re, sys, time, urllib.error, urllib.parse, urllib.request, glob, os

out, seed = sys.argv[1], int(sys.argv[2])
n = int(sys.argv[3]) if len(sys.argv) > 3 else 100
repo = sys.argv[4] if len(sys.argv) > 4 else '.'
UA = {'User-Agent': 'yomeru-test-fetch/0.1'}
API = 'https://ja.wikinews.org/w/api.php?'


def get(params):
    u = API + urllib.parse.urlencode({**params, 'format': 'json'})
    for attempt in range(4):
        try:
            return json.load(urllib.request.urlopen(urllib.request.Request(u, headers=UA)))
        except urllib.error.HTTPError:
            time.sleep(20 * (attempt + 1))
    return None


used = set()
for f in glob.glob(os.path.join(repo, 'data/grammar-news*.txt')):
    for line in open(f, encoding='utf-8'):
        m = re.match(r'# (\d+)$', line.strip())
        if m:
            k = int(m.group(1))
            # Old sets: page id + 2 digits; new: page id + 3 digits. Mark both
            # readings used: a spurious exclusion costs nothing.
            used.add(k // 100)
            used.add(k // 1000)


def split(line):
    res, buf, depth = [], '', 0
    for c in line:
        buf += c
        if c in '「『':
            depth += 1
        elif c in '」』':
            depth = max(0, depth - 1)
        elif c == '。' and depth == 0:
            res.append(buf.strip())
            buf = ''
    return res


def candidates(text):
    """(place, paragraph, sentence) of the sentences that pass the filters."""
    res, i = [], 0
    for p, line in enumerate(text.split('\n')):
        line = line.strip()
        if not line or line.startswith('【') or line.startswith('=='):
            continue
        for s in split(line):
            i += 1
            if not (12 <= len(s) <= 45):
                continue
            if s.count('「') != s.count('」') or s[0] in '」』、':
                continue
            if re.search(r'[A-Za-zＡ-Ｚａ-ｚ]{2,}|http|（|\(', s):
                continue
            if not re.search(r'[぀-ゟ]{3}', s):
                continue
            res.append((i, p, s))
    return res


rng = random.Random(seed)
arts, pick, tries = {}, [], 0
while len(pick) < n and tries < 60:
    tries += 1
    d = get({'action': 'query', 'list': 'random', 'rnnamespace': 0, 'rnlimit': 20})
    time.sleep(2)
    if not d:
        continue
    for r in d['query']['random']:
        pid = r['id']
        if pid in used or str(pid) in arts or len(pick) >= n:
            continue
        e = get({'action': 'query', 'prop': 'extracts', 'explaintext': 1, 'pageids': pid})
        time.sleep(1)
        text = e and e['query']['pages'].get(str(pid), {}).get('extract')
        if not text:
            continue
        arts[str(pid)] = (r['title'], text)
        cands = candidates(text)
        rng.shuffle(cands)
        took = []
        for i, p, s in cands:
            if len(took) == 2 or len(pick) + len(took) >= n:
                break
            if all(p != q for _, q, _ in took) and i < 1000:
                took.append((i, p, s))
        pick += [(pid * 1000 + i, s) for i, _, s in took]
os.makedirs(out, exist_ok=True)
json.dump(arts, open(os.path.join(out, 'arts.json'), 'w'), ensure_ascii=False)
open(os.path.join(out, 'sample.tsv'), 'w', encoding='utf-8').write(
    ''.join(f'{k}\t{s}\n' for k, s in pick))
print(len(arts), 'articles', len(pick), 'sentences', 'from', len({k // 1000 for k, _ in pick}), 'articles')
