#!/usr/bin/env python3
"""Builds Word Guess's word lists: data/guesses.txt (every word you may type) and data/answers.txt (the hidden
words, in the fixed order the daily word walks through).

Inputs (download them yourself; nothing is fetched here):

  ENABLE  enable1.txt, the Enhanced North American Benchmark LExicon, public domain.
          https://raw.githubusercontent.com/dolph/dictionary/master/enable1.txt
          (the script prints its sha256; WORDS.md records the one used)
  12dicts 12dicts 6.0.2 by Alan Beale, public domain ("acknowledgment requested"), file Lemmatized/2+2+3frq.txt.
          http://downloads.sourceforge.net/wordlist/12dicts-6.0.2.zip, see http://wordlist.aspell.net/12dicts/

Run from anywhere:

  python apps/word-guess/tools/gen_words.py --enable enable1.txt --frq 12dicts/Lemmatized/2+2+3frq.txt

Filters:

  guesses  every five-letter ENABLE word (lowercase a-z only), sorted. The app packs each into 25 bits at build time
           (`src/words.rs`) and finds a typed word by binary search.
  answers  five-letter head words (lemmas: no plural or past forms) of 2+2+3frq in frequency classes 1..MAX_CLASS
           (the most common English words), lowercase a-z only (no proper nouns), that ENABLE has too, minus
           - words ending in "s" whose first four letters are a word (plural-looking: "jeans", "blues"),
           - BLOCK: offensive, crude or upsetting words.
           Shuffled with a fixed seed by a self-contained PRNG (splitmix64 + Fisher-Yates), so the order is the same
           on every machine and Python version. The daily word for local date D is
           answers[(days from 2026-12-01 to D) mod len(answers)].

Changing either list changes every future daily word: raise the app's version and say so in the changelog.
"""

import argparse
import hashlib
import pathlib
import re

MAX_CLASS = 16
SEED = 0x57_47_2026_1201  # "WG", 2026-12-01

# Words that may be valid but are no fun to be handed as the word of the day.
BLOCK = set(
    """
    bitch whore pussy penis dildo semen sperm horny boobs booby busty butch enema feces urine pubic
    negro gypsy gipsy honky kraut spick dykes homos queer skank bimbo pimps porno sexed
    lynch slave rapes raped nazis idiot moron fatso fatty hussy prick cunts dicks titty turds
    bigot booty chink jihad kinky mammy pygmy welsh dutch roman mecca wacko loony leper fecal sissy lusty
    nappy grope vomit obese
    """.split()
)
assert all(len(w) == 5 for w in BLOCK)
KEEP_S = {"chaos", "ethos", "bonus", "focus", "virus"}  # end in s, not plurals


def enable_words(path):
    words = set()
    for line in pathlib.Path(path).read_text(encoding="ascii").splitlines():
        w = line.strip()
        if re.fullmatch(r"[a-z]+", w):
            words.add(w)
    return words


def frequency_lemmas(path):
    """(class, head word) in file order; inflected forms (indented lines) are skipped."""
    cls = 0
    out = []
    for line in pathlib.Path(path).read_text(encoding="latin-1").splitlines():
        m = re.match(r"^-+ (\d+) -+", line)
        if m:
            cls = int(m.group(1))
        elif line and not line[0].isspace():
            out.append((cls, line.strip()))
    return out


def splitmix64(state):
    while True:
        state = (state + 0x9E3779B97F4A7C15) & 0xFFFFFFFFFFFFFFFF
        z = state
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & 0xFFFFFFFFFFFFFFFF
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & 0xFFFFFFFFFFFFFFFF
        yield z ^ (z >> 31)


def shuffle(items, seed):
    rng = splitmix64(seed)
    items = list(items)
    for i in range(len(items) - 1, 0, -1):
        j = next(rng) % (i + 1)
        items[i], items[j] = items[j], items[i]
    return items


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--enable", required=True, help="enable1.txt")
    ap.add_argument("--frq", required=True, help="12dicts Lemmatized/2+2+3frq.txt")
    ap.add_argument("--out", default=str(pathlib.Path(__file__).resolve().parent.parent / "data"))
    args = ap.parse_args()

    enable = enable_words(args.enable)
    guesses = sorted(w for w in enable if len(w) == 5)

    answers = []
    seen = set()
    for cls, w in frequency_lemmas(args.frq):
        if cls > MAX_CLASS or w in seen or not re.fullmatch(r"[a-z]{5}", w) or w not in enable:
            continue
        if w in BLOCK:
            continue
        if w.endswith("s") and w not in KEEP_S and not w.endswith(("ss", "us", "is")) and w[:4] in enable:
            continue
        seen.add(w)
        answers.append(w)
    answers = shuffle(sorted(answers), SEED)

    assert set(answers) <= set(guesses)
    assert len(guesses) < 1 << 16, "answers are stored as u16 indices into the guesses"

    out = pathlib.Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    (out / "guesses.txt").write_bytes("".join(w + "\n" for w in guesses).encode("ascii"))
    (out / "answers.txt").write_bytes("".join(w + "\n" for w in answers).encode("ascii"))
    sha = hashlib.sha256(pathlib.Path(args.enable).read_bytes()).hexdigest()
    print(f"guesses {len(guesses)}, answers {len(answers)}, enable1.txt sha256 {sha}")


if __name__ == "__main__":
    main()
