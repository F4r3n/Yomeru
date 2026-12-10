#!/usr/bin/env python3
"""Bunpro's study order, for an entry's `rank`: fetches bunpro.jp's public
grammar list (nothing is stored) and prints `level  order  title` for the
points whose title holds one of the given strings, or for a whole level.

    python3 -I bunpro.py てもいい まえに
    python3 -I bunpro.py --level N4
"""
import argparse
import json
import re
import urllib.request

URL = "https://bunpro.jp/grammar_points"
LEVELS = {"JLPT5": "N5", "JLPT4": "N4", "JLPT3": "N3", "JLPT2": "N2", "JLPT1": "N1"}


def points():
    req = urllib.request.Request(URL, headers={"User-Agent": "Mozilla/5.0"})
    html = urllib.request.urlopen(req, timeout=30).read().decode("utf-8")
    data = re.search(r'<script id="__NEXT_DATA__"[^>]*>(.*?)</script>', html, re.S)
    for p in json.loads(data.group(1))["props"]["pageProps"]["grammarPoints"]:
        yield LEVELS.get(p["level"], p["level"]), p["grammar_order"], p["title"].strip()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("terms", nargs="*")
    ap.add_argument("--level")
    a = ap.parse_args()
    for level, order, title in sorted(points(), key=lambda p: p[1]):
        if a.level and level != a.level:
            continue
        if a.terms and not any(t in title for t in a.terms):
            continue
        print(f"{level}\t{order}\t{title}")


main()
