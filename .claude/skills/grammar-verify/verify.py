"""Walks data/grammar.toml point by point for the grammar-verify skill.

  python3 -I verify.py next [--facts]     the next unverified point, in file order
  python3 -I verify.py show ID [--facts]  one point's block, as written
  python3 -I verify.py check ID [--full]  run every check, then mark it verified
  python3 -I verify.py done ID            mark a point verified (no checks)
  python3 -I verify.py status             how many are verified

--facts adds bee's fact sheet for the pattern. check fails on: check.py
errors, a LONG or OVERLAP warning for this point (WORDY is only a hint),
one of its sentences repeated in another entry, a prose line over 80
characters, or a failing grammar-core test. --full also runs sentence-core and build-grammar (do it
once per batch).

Progress lives outside the repo, in ~/.cache/yomeru-grammar/verified.txt
(one id per line), so later sessions pick up where this one stopped.
"""

import re
import subprocess
import sys
import tomllib
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
GRAMMAR = REPO / "data" / "grammar.toml"
POINTS = REPO / ".claude" / "skills" / "grammar-points"
CACHE = Path.home() / ".cache" / "yomeru-grammar"
DONE = CACHE / "verified.txt"
ZIP = CACHE / "bee.zip"
MAX_LINE = 80


def blocks():
    """Every [[point]] block, as (id, text), in file order."""
    text = GRAMMAR.read_text(encoding="utf-8")
    parts = re.split(r"(?m)^(?=\[\[point\]\]$)", text)
    out = []
    for part in parts[1:]:
        m = re.search(r'(?m)^id = "([^"]+)"$', part)
        if m is None:
            sys.exit(f"a [[point]] block has no id: {part[:80]!r}")
        out.append((m.group(1), part.rstrip() + "\n"))
    return out


def verified():
    if not DONE.exists():
        return []
    return [l.strip() for l in DONE.read_text(encoding="utf-8").splitlines() if l.strip()]


def find(all_blocks, pid):
    for i, (bid, text) in enumerate(all_blocks):
        if bid == pid:
            return i, text
    sys.exit(f"no point with id {pid!r}")


def mark_done(pid, done, total):
    if pid in done:
        print(f"{pid} was already verified")
        return
    DONE.parent.mkdir(parents=True, exist_ok=True)
    with open(DONE, "a", encoding="utf-8") as f:
        f.write(pid + "\n")
    print(f"{pid} verified ({len(done) + 1} of {total})")


def print_point(all_blocks, i, facts):
    text = all_blocks[i][1]
    print(f"# point {i + 1} of {len(all_blocks)}\n{text}")
    if not facts:
        return
    m = re.search(r'(?m)^pattern = "([^"]+)"$', text)
    if m is None:
        sys.exit("the point has no pattern line")
    out = run([sys.executable, "-I", POINTS / "bee.py", "facts", ZIP, m.group(1)])
    if out.returncode != 0:
        sys.exit(f"bee.py failed:\n{out.stdout}{out.stderr}")
    print("\n".join(line[:2500] for line in out.stdout.splitlines()))


def run(cmd):
    return subprocess.run(cmd, cwd=REPO, capture_output=True, text=True)


def bare(ja):
    return ja.replace("{", "").replace("}", "")


def own_problems(pid, text):
    """Repeated sentences and over-long prose lines in one point."""
    problems = []
    points = tomllib.loads(GRAMMAR.read_text(encoding="utf-8"))["point"]
    elsewhere = {
        bare(ex["ja"]): p["id"]
        for p in points if p["id"] != pid
        for ex in p.get("examples", [])
    }
    point = next(p for p in points if p["id"] == pid)
    for ex in point.get("examples", []):
        other = elsewhere.get(bare(ex["ja"]))
        if other:
            key = ex.get("id") or ex.get("tatoeba")
            problems.append(f"{key} repeats a sentence of {other}: {ex['ja']}")
    for line in text.splitlines():
        if len(line) > MAX_LINE and not line.lstrip().startswith(("{", "\"", "forms", "formation", "related", "covers", "inside_glosses")):
            problems.append(f"line over {MAX_LINE} characters: {line[:60]}…")
    return problems


def check(pid, text, full):
    """Every check for one point; True when all pass."""
    ok = True
    out = run([sys.executable, "-I", POINTS / "check.py", ZIP])
    for line in out.stdout.splitlines():
        if line.startswith(("LONG", "OVERLAP")):
            mine = line.split(":", 1)[0].split()[-1] == pid
            print(("FAIL " if mine else "elsewhere: ") + line)
            ok &= not mine
        elif line.startswith("WORDY"):
            if line.split(":", 1)[0].split()[-1] == pid:
                print("hint: " + line)
        elif "errors" in line or "overlap check" in line or line.startswith("  "):
            print(line)
    if out.returncode != 0:
        print(f"FAIL check.py reports errors{out.stderr and chr(10) + out.stderr}")
        ok = False
    for problem in own_problems(pid, text):
        print("FAIL " + problem)
        ok = False
    tests = [["cargo", "test", "-q", "-p", "grammar-core"]]
    if full:
        tests += [["cargo", "test", "-q", "-p", "sentence-core"], ["cargo", "xtask", "build-grammar"]]
    for cmd in tests:
        out = run(cmd)
        if out.returncode != 0:
            print(f"FAIL {' '.join(cmd)}:\n" + "\n".join((out.stdout + out.stderr).splitlines()[-30:]))
            ok = False
        else:
            print(f"ok {' '.join(cmd)}")
    return ok


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    cmd, args = sys.argv[1], [a for a in sys.argv[2:] if not a.startswith("--")]
    flags = {a for a in sys.argv[2:] if a.startswith("--")}
    if flags - {"--facts", "--full"}:
        sys.exit(f"unknown option {sorted(flags - {'--facts', '--full'})[0]}\n{__doc__}")
    all_blocks = blocks()
    done = set(verified())
    if cmd == "next":
        for i, (bid, text) in enumerate(all_blocks):
            if bid not in done:
                print_point(all_blocks, i, "--facts" in flags)
                return
        print("every point is verified")
    elif cmd == "show" and len(args) == 1:
        i, _ = find(all_blocks, args[0])
        print_point(all_blocks, i, "--facts" in flags)
    elif cmd == "check" and len(args) == 1:
        _, text = find(all_blocks, args[0])
        if not check(args[0], text, "--full" in flags):
            sys.exit(f"{args[0]} not marked verified: fix the FAIL lines")
        mark_done(args[0], done, len(all_blocks))
    elif cmd == "done" and len(args) == 1:
        find(all_blocks, args[0])
        mark_done(args[0], done, len(all_blocks))
    elif cmd == "status":
        ids = {bid for bid, _ in all_blocks}
        stale = sorted(done - ids)
        print(f"{len(done & ids)} of {len(ids)} verified")
        if stale:
            print("ids no longer in grammar.toml: " + ", ".join(stale))
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
