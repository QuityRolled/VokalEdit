#!/usr/bin/env python3
"""Regenerate TurkceTamlar.json exactly from the syllable table.

Keys use ASCII spelling: ç=ch, ş=sh, ö=oe, ü=ue, ı=eu, ğ=g.
"""
import json
import pathlib

VOWELS = [("a", "a."), ("ae", "E."), ("e", "e."), ("E", "E."), ("eu", "I."), ("i", "i."), ("o", "o."), ("oe", "O."), ("u", "u."), ("ue", "U.")]
CONSONANTS = [("b", "b."), ("by", "by."), ("c", "c."), ("ch", "C."), ("d", "d."), ("dy", "dy."), ("f", "f."), ("g", "g."), ("gy", "gy."), ("h", "h."), ("hy", "hy."), ("j", "j."), ("k", "k."), ("ky", "ky."), ("l", "l."), ("ly", "ly."), ("m", "m."), ("my", "my."), ("n", "n."), ("ng", "ng."), ("ny", "ny."), ("p", "p."), ("py", "py."), ("r", "r."), ("rr", "rr."), ("ry", "ry."), ("s", "s."), ("sh", "S."), ("t", "t."), ("ty", "ty."), ("ts", "ts."), ("th", "th."), ("w", "w."), ("v", "v."), ("y", "y."), ("z", "z.")]

data = []
for vowel, token in VOWELS:
    data.append({"w": vowel, "p": token})
for consonant, token in CONSONANTS:
    data.append({"w": consonant, "p": token})
for vowel, vtoken in VOWELS:
    for consonant, ctoken in CONSONANTS:
        data.append({"w": vowel + consonant, "p": f"{vtoken} {ctoken}"})
for consonant, ctoken in CONSONANTS:
    for vowel, vtoken in VOWELS:
        data.append({"w": consonant + vowel, "p": f"{ctoken} {vtoken}"})
for consonant, ctoken in CONSONANTS:
    for vowel, vtoken in VOWELS:
        for coda, codatoken in CONSONANTS:
            data.append({"w": consonant + vowel + coda, "p": f"{ctoken} {vtoken} {codatoken}"})

out = json.dumps({"data": data}, ensure_ascii=False, indent=2)
path = pathlib.Path(__file__).with_name("TurkceTamlar.json")
path.write_text(out, encoding="utf-8")
print(f"Wrote {len(data)} entries to {path}")
