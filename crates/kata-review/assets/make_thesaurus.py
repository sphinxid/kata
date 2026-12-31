#!/usr/bin/env python3
"""Makes thesaurus.txt.gz from the files of WordNet 3.0.

    make_thesaurus.py /usr/share/wordnet thesaurus.txt.gz

On Debian and Ubuntu these files are in the package wordnet-base. A line is a meaning:

    KIND word:COUNT,word,...|similar words|more general words

KIND is n, v, a or r. COUNT says how often the word had this meaning in the texts that were counted.
Lines with "x" name a form and the words that it is made from: "x went go".
"""
import collections
import gzip
import sys

SOURCE, RESULT = sys.argv[1:]
KINDS = {"noun": "n", "verb": "v", "adj": "a", "adv": "r"}
# Meanings that WordNet itself marks as belonging to these are left out, and words that have mostly
# such meanings.
RUDE = {"ethnic slur", "disparagement", "obscenity", "vulgarism", "depreciation"}


def lines(name):
    with open(f"{SOURCE}/{name}", encoding="latin-1") as file:
        return [line.rstrip("\n") for line in file if not line.startswith("  ")]


counts = {}
for line in lines("cntlist.rev"):
    key, _, count = line.split()
    counts[key] = int(count)

sets = {}
for name, kind in KINDS.items():
    for line in lines(f"data.{name}"):
        parts = line.split(" | ")[0].split()
        number = int(parts[3], 16)
        words, ids = parts[4 : 4 + 2 * number : 2], parts[5 : 5 + 2 * number : 2]
        words = [w.split("(")[0] for w in words]
        rest = parts[4 + 2 * number :]
        links = [rest[1 + 4 * n : 5 + 4 * n] for n in range(int(rest[0]))]
        code = "nvasr".index(parts[2]) + 1
        sets[kind, parts[0]] = (words, ids, links, f"{code}:{parts[1]}", parts[2])

rude = set()
for key, (words, _, links, _, _) in sets.items():
    for sign, at, kind, ends in links:
        if sign == ";u" and RUDE & {w.replace("_", " ") for w in sets[kind, at][0]}:
            first = int(ends[:2], 16)
            rude |= {(key, n) for n in range(len(words)) if first in (0, n + 1)}
bad = collections.Counter(sets[key][0][n].lower() for key, n in rude)
all_meanings = collections.Counter(w.lower() for words, *_ in sets.values() for w in words)
slurs = {word for word, number in bad.items() if 2 * number >= all_meanings[word]}


def clean(key):
    words = sets[key][0]
    kept = [w for n, w in enumerate(words) if (key, n) not in rude and "," not in w]
    return [w.replace("_", " ") for w in kept if w.lower() not in slurs]


def linked(key, signs):
    out = []
    for sign, at, kind, _ in sets[key][2]:
        if sign in signs:
            out += clean((kind, at))
    return out


out = []
for key, (words, ids, links, place, kind) in sets.items():
    own = clean(key)
    if not own:
        continue
    head = ""
    if kind == "s":
        for sign, at, other, _ in links:
            if sign == "&":
                first = sets[other, at]
                head = f"{first[0][0].lower()}:{first[1][0].zfill(2)}"
                break
    number = {}
    for word, lex in zip(words, ids):
        sense = f"{word.lower()}%{place}:{int(lex, 16):02}:{head or ':'}"
        number[word.replace("_", " ")] = counts.get(sense, 0)
    seen = {w.lower() for w in own}
    fresh = lambda found: [w for w in found if not (w.lower() in seen or seen.add(w.lower()))]
    similar = fresh(linked(key, ["&", "^"]))
    general = fresh(linked(key, ["@"])) if len(own) + len(similar) < 4 else []
    if len(own) + len(similar) + len(general) < 2:
        continue
    text = ",".join(f"{w}:{number[w]}" if number[w] else w for w in own)
    text = f"{key[0]} {text}|{','.join(similar)}|{','.join(general)}".rstrip("|")
    out.append((-sum(number.values()), text))
# The usual meanings first
out.sort(key=lambda item: (item[0], item[1].lower()))

forms = collections.OrderedDict()
for name in KINDS:
    for line in lines(f"{name}.exc"):
        form, *bases = line.replace("_", " ").split() if "_" not in line else line.split()
        forms.setdefault(form.replace("_", " "), []).extend(b.replace("_", " ") for b in bases)
text = [item[1] for item in out]
text += [f"x {form},{','.join(dict.fromkeys(bases))}" for form, bases in forms.items() if form not in slurs]
data = ("\n".join(text) + "\n").encode()
with open(RESULT, "wb") as file, gzip.GzipFile("", "wb", 9, file, 0) as packed:
    packed.write(data)
print(f"{len(out)} meanings, {len(forms)} forms, {len(data)} bytes, {len(slurs)} words left out")
