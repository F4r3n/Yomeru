---
name: grammar-verify
description: Verify one existing grammar point of data/grammar.toml at a time, in file order — check its explanation and notes against bee-san's grammar dictionary ("bee"), check its examples, and add at least one new example. Trigger when the user asks to verify, check or review a grammar point (or "the next one"), to go through the grammar points one by one, or to "use bee" on a point. For writing new entries or whole batches, use grammar-points instead.
---

# Verify a grammar point

In file order. One point per turn unless the user asks to keep going. Every rule of the
**grammar-points** skill applies (read its SKILL.md once per session if you
haven't): above all, **bee's wording and example sentences never go into the
repo**, not even adapted; a fact learned there is rewritten from scratch.

Scripts: this folder's `verify.py`, and grammar-points' `bee.py`,
`tatoeba.py`, `check.py`. Run them with `python3 -I`. `ZIP` is
`~/.cache/yomeru-grammar/bee.zip` (missing? grammar-points says how to get it).

```bash
S=/home/guillaumek/Git/japanese/Yomeru/.claude/skills
ZIP=~/.cache/yomeru-grammar/bee.zip
```

## Steps

1. **Pick.** `python3 -I $S/grammar-verify/verify.py next --facts` prints
   the next unverified point's block and bee's fact sheet for it (or
   `show ID --facts` for one the user names).
2. **Judge it yourself first**, before the fact sheet: is each rule,
   contrast and "never/only" true? Is the meaning line right? Does the
   formation match the examples?
3. **Facts.** Read the fact sheet from step 1; when the pattern finds
   nothing, try a main form: `python3 -I $S/grammar-points/bee.py facts
   $ZIP <form>`. Look for: a wrong
   rule, a claim the sources contradict (a note ruling out a use they show
   as fine), a missing use or meaning, a missing pitfall, register or
   look-alike. When the ZIP has no row, the site's `search.json`
   (bee-san.github.io/bees-ultimate-grammar-dictionary/) lists every
   page: match `expression`, fetch its `path`. Don't read more of bee than
   needed.
4. **Examples.** For each: natural Japanese, faithful English, English that
   leads to *this* point (production cards prompt with it), vocabulary at
   the entry's level, under ~26 chars. Note gaps: a formation line or a
   use from the notes with no example, near-duplicates.
5. **Fix and add.** Rewrite wrong or missing facts in your own words;
   explanation and notes have no word limit, so add every fact that
   matters. Notes still in one paragraph become a list of short
   notes when you change them (see grammar-points' **notes**), and
   in-line examples in the explanation move to a paragraph of their own
   (see grammar-points' **explanation**). Add **at
   least one** example, aimed at a gap from step 4: Tatoeba first (`python3 -I $S/grammar-points/tatoeba.py
   '<regex>' --count 10`, copied exactly), else our own
   (`source = "yomeru"`, next `y<n>`, never a removed number). Never base
   one on a sentence you read in bee. An entry holds 5–10 examples: at 10,
   replace the weakest instead (its key is retired). A replaced sentence
   gets a new key. A new form the examples use (a past
   〜てもよかった) goes in `forms`, or production reviews reject it; a
   form no check can find (a bare plain-past かった) can't be an example.
   `grammar-core`'s answer_check test catches both: run it every point.
   Edit with a `python3 -` script of exact `str.replace` pairs, each with
   `assert s.count(old) == 1`; never Read the whole file.
6. **Check**: `python3 -I $S/grammar-verify/verify.py check ID` runs
   check.py, looks for this point's own sentences repeated in other entries
   and prose lines over 80 characters (wrap at ~75), runs grammar-core's
   tests, and marks the point verified only when all pass. Fix every FAIL
   line (an OVERLAP hit means rewriting the sentence) and run it again.
   Add `--full` on the last point of a batch: it also runs sentence-core's
   tests and `cargo xtask build-grammar`.
7. **Log** it: append a section to `docs/grammar-verify.md`,
   `## <seq>. <pattern> (`<id>`, <level>)`, with short bullets: what the
   sources confirmed (in our words, never their text), each change to
   formation/explanation/notes/forms, examples replaced (and why) and
   added. Nothing to change still gets a section saying so.
8. **Report**, short: the point and its progress (`verify.py status`); what
   the sources confirmed; what was wrong and how it changed; examples
   judged, added or replaced, each with its English; disagreements with a
   source you did not adopt. Remind that `cargo xtask grammar-audio` must
   run for new sentences and that nothing is committed. Name the next point.
