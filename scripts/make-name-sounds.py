#!/usr/bin/env python3
"""Make crates/core/data/name-sounds.txt.gz: how to say the many names the
DJ voice's own British dictionary doesn't have (Elvis, Metallica, Taylor).

    python3 scripts/make-name-sounds.py cmudict.dict lexicon-gb-en.txt

cmudict.dict is Carnegie Mellon's pronouncing dictionary
(https://github.com/cmusphinx/cmudict, BSD licence, see
crates/core/data/CMUDICT-LICENSE). lexicon-gb-en.txt comes with the Kokoro
voice; words it has are left out. American sounds are written as a British
speaker would say them, in Kokoro's own letters.
"""
import gzip
import pathlib
import re
import sys

CONS = {"B": "b", "CH": "ʧ", "D": "d", "DH": "ð", "F": "f", "G": "ɡ", "HH": "h", "JH": "ʤ", "K": "k", "L": "l", "M": "m", "N": "n",
        "NG": "ŋ", "P": "p", "R": "ɹ", "S": "s", "SH": "ʃ", "T": "t", "TH": "θ", "V": "v", "W": "w", "Y": "j", "Z": "z", "ZH": "ʒ"}
VOW = {"AA": "ɒ", "AE": "a", "AH": "ʌ", "AO": "ɔː", "AW": "W", "AY": "I", "EH": "ɛ", "ER": "ɜː", "EY": "A", "IH": "ɪ", "IY": "iː",
       "OW": "Q", "OY": "Y", "UH": "ʊ", "UW": "uː"}
# A vowel before an r that a British speaker doesn't sound.
BEFORE_R = {"AA": "ɑː", "AO": "ɔː", "EH": "ɛː", "IH": "ɪə", "IY": "ɪə", "UH": "ɔː", "AY": "Iə", "AW": "Wə"}


def british(phones):
    out = []
    n = len(phones)
    k = 0
    while k < n:
        p = phones[k].rstrip("012")
        stress = {"1": "ˈ", "2": "ˌ"}.get(phones[k][-1], "")
        nxt = phones[k + 1].rstrip("012") if k + 1 < n else ""
        after = phones[k + 2].rstrip("012") if k + 2 < n else ""
        if p in CONS:
            out.append(CONS[p])
        elif nxt == "R" and p in BEFORE_R and after not in VOW:
            out.append(stress + BEFORE_R[p])
            k += 1  # the r is silent
        elif p == "ER":
            out.append(stress + "ɜː" if stress else "ə")
            if nxt in VOW:
                out.append("ɹ")
        elif p == "AH" and not stress:
            out.append("ᵊ" if nxt in ("L", "N") and after not in VOW and out else "ə")
        elif p == "IY" and not stress:
            out.append("i")
        elif p == "AA" and k == n - 1:
            out.append(stress + "ɑː")
        else:
            out.append(stress + VOW[p])
        k += 1
    return "".join(out)


def main():
    dict_path, lexicon_path = map(pathlib.Path, sys.argv[1:3])
    known = {line.split(" ", 1)[0].lower() for line in lexicon_path.read_text("utf-8").splitlines()}
    lines = []
    for line in dict_path.read_text("utf-8").splitlines():
        word, *phones = line.split("#")[0].split()
        # Second pronunciations are "word(2)"; possessives are worked out in the app.
        if not re.fullmatch(r"[a-z][a-z']*", word) or word.endswith("'s") or word in known:
            continue
        lines.append(f"{word} {british(phones)}")
    out = pathlib.Path(__file__).parent.parent / "crates/core/data/name-sounds.txt.gz"
    out.write_bytes(gzip.compress(("\n".join(sorted(set(lines))) + "\n").encode(), 9, mtime=0))
    print(f"{len(lines)} words, {out.stat().st_size} bytes")


if __name__ == "__main__":
    main()
