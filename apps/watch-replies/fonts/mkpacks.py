#!/usr/bin/env python3
"""Builds the word packs: packs/<lang>.txt -> packs/<lang>.pack (the file the phone sends to the watch).

Source: one word per line (likeliest first), a line `---`, then next-word lines `word=a,b,c`.
Pack:   ver u8 | words_len u16 LE | next_len u16 LE | words | next      (both sections end with a newline)
Bump VER in the txt (first line `#ver N`) whenever the content changes: the phone re-sends a pack when the watch's
version differs. Run from the watch-replies folder: python3 fonts/mkpacks.py
Copy the .pack files to the phone app's app/src/main/assets/packs/."""
import pathlib, struct, sys
root = pathlib.Path(__file__).resolve().parent.parent / "packs"
for src in sorted(root.glob("*.txt")):
    lines = src.read_text(encoding="utf8").split("\n")
    ver = int(lines[0].split()[1]) if lines[0].startswith("#ver ") else 1
    body = "\n".join(lines[1:] if lines[0].startswith("#ver ") else lines)
    words, _, nxt = body.partition("---\n")
    w, n = words.encode(), nxt.encode()
    for line in words.split("\n"):
        assert len(line.encode()) <= 31, f"{src.name}: word too long: {line}"  # the watch keeps 31 bytes per suggestion
    assert len(w) < 65536 and len(n) < 65536 and 1 <= ver < 256
    out = src.with_suffix(".pack")
    out.write_bytes(struct.pack("<BHH", ver, len(w), len(n)) + w + n)
    print(f"{out.name}: v{ver}, {5 + len(w) + len(n)} bytes")
