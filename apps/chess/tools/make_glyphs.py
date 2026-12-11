#!/usr/bin/env python3
"""Draws the six chess pieces as vector shapes, rasterises them and writes app/src/glyph_data.rs.

Big pieces are 36x36 pixels, medium pieces 24x24 (for the captured-pieces rows). Every pixel is a palette index:
0 clear, 1 outline, 2 body, 3 shade (lower right), 4 light (upper left), 5 detail.
Run:  python3 tools/make_glyphs.py [sheet.png]   (the optional PNG is an enlarged contact sheet)
"""
import sys
import numpy as np
from PIL import Image, ImageDraw

SS = 8  # supersampling


def raster(draw_fn, size, scale, ox, oy):
    """draw_fn(d, S) draws in a 34x34 design grid through S(x, y) -> pixel coordinates; returns (body, detail) bool arrays."""
    layers = []
    for mode in (0, 1):
        im = Image.new("L", (size * SS, size * SS), 0)
        d = ImageDraw.Draw(im)
        S = lambda x, y: ((ox + x * scale) * SS, (oy + y * scale) * SS)
        draw_fn(d, S, scale, mode)
        a = np.asarray(im.resize((size, size), Image.BOX), dtype=np.float32) / 255.0
        layers.append(a >= 0.5)
    return layers


def shift(a, dy, dx):
    out = np.zeros_like(a)
    h, w = a.shape
    ys, yd = (slice(0, h - dy), slice(dy, h)) if dy >= 0 else (slice(-dy, h), slice(0, h + dy))
    xs, xd = (slice(0, w - dx), slice(dx, w)) if dx >= 0 else (slice(-dx, w), slice(0, w + dx))
    out[yd, xd] = a[ys, xs]
    return out


def dilate(a):
    out = a.copy()
    for dy in (-1, 0, 1):
        for dx in (-1, 0, 1):
            out |= shift(a, dy, dx)
    return out


def compose(body, detail, shaded=True, w=2):
    body = body.copy()
    idx = np.zeros(body.shape, dtype=np.uint8)
    idx[dilate(body) & ~body] = 1
    idx[body] = 2
    if shaded:
        shade = body & ~shift(body, -w, -w)  # M[y+w, x+w] empty: near the lower right edge
        light = body & ~shift(body, w, w)    # M[y-w, x-w] empty: near the upper left edge
        idx[light] = 4
        idx[shade] = 3
        idx[body & ~shade & ~light] = 2
    idx[detail & body] = 5
    return idx


# ---- shapes, on a 34x34 grid; mode 0 = body, mode 1 = detail (engraved lines, eyes) ----

def base(d, S, k, mode):
    if mode == 0:
        d.rounded_rectangle([S(5, 28.5), S(29, 33)], radius=1.6 * k * SS, fill=255)
        d.rounded_rectangle([S(7.5, 25.5), S(26.5, 29)], radius=1.2 * k * SS, fill=255)


def pawn(d, S, k, mode):
    if mode == 0:
        d.ellipse([S(11.2, 3.5), S(22.8, 15)], fill=255)          # head
        d.rounded_rectangle([S(11, 14.2), S(23, 17.4)], radius=1.4 * k * SS, fill=255)  # collar
        d.polygon([S(14, 16.5), S(20, 16.5), S(24, 27), S(10, 27)], fill=255)           # body
    base(d, S, k, mode)


def rook(d, S, k, mode):
    if mode == 0:
        d.rectangle([S(8, 4), S(26, 10.5)], fill=255)             # crown block
        d.polygon([S(10.5, 10), S(23.5, 10), S(22.5, 15.5), S(25, 27), S(9, 27), S(11.5, 15.5)], fill=255)
        d.rectangle([S(7.5, 9.5), S(26.5, 12.5)], fill=255)       # collar
    else:
        for x0 in (12.4, 19.4):                                    # battlement notches
            d.rectangle([S(x0, 3), S(x0 + 2.2, 6.6)], fill=255)
        d.rectangle([S(9, 12.3), S(25, 13.1)], fill=255)           # collar line
        d.rectangle([S(14.5, 18), S(19.5, 18.9)], fill=255)
    base(d, S, k, mode)


def bishop(d, S, k, mode):
    if mode == 0:
        d.ellipse([S(15, 1.6), S(19, 5.6)], fill=255)              # finial
        d.polygon([S(17, 3.5), S(22, 9), S(22.6, 14), S(20.5, 18), S(13.5, 18), S(11.4, 14), S(12, 9)], fill=255)
        d.ellipse([S(11.4, 8), S(22.6, 19)], fill=255)
        d.rounded_rectangle([S(10.5, 17.6), S(23.5, 21.2)], radius=1.4 * k * SS, fill=255)  # collar
        d.polygon([S(13.5, 20.5), S(20.5, 20.5), S(24, 27), S(10, 27)], fill=255)
    else:
        d.line([S(14.2, 12.4), S(19.8, 7.2)], fill=255, width=int(1.7 * k * SS))     # mitre slit
        d.rectangle([S(11.5, 18.4), S(22.5, 19.2)], fill=255)
    base(d, S, k, mode)


def queen(d, S, k, mode):
    if mode == 0:
        crown = [(6.8, 19), (4.8, 9.5), (10.6, 14.8), (12, 6.8), (14.9, 14.2), (17, 5.2), (19.1, 14.2), (22, 6.8),
                 (23.4, 14.8), (29.2, 9.5), (27.2, 19)]
        d.polygon([S(x, y) for x, y in crown], fill=255)
        for px, h in ((4.8, 8.6), (12, 5.6), (17, 4.0), (22, 5.6), (29.2, 8.6)):
            d.ellipse([S(px - 2.2, h - 2.2), S(px + 2.2, h + 2.2)], fill=255)          # ball on each point
        d.rounded_rectangle([S(6.6, 17.4), S(27.4, 21.4)], radius=1.5 * k * SS, fill=255)  # band
        d.polygon([S(10, 20.8), S(24, 20.8), S(25.5, 27), S(8.5, 27)], fill=255)
    else:
        d.rectangle([S(7.4, 18.6), S(26.6, 19.4)], fill=255)
    base(d, S, k, mode)


def king(d, S, k, mode):
    if mode == 0:
        d.rectangle([S(15.4, 0.8), S(18.6, 9.6)], fill=255)        # cross, upright
        d.rectangle([S(12, 3), S(22, 6.2)], fill=255)              # cross, arm
        d.ellipse([S(9.2, 8.2), S(24.8, 17.5)], fill=255)  # crown dome
        d.rounded_rectangle([S(8.5, 16.8), S(25.5, 20.8)], radius=1.4 * k * SS, fill=255)
        d.polygon([S(11, 20.3), S(23, 20.3), S(25.5, 27), S(8.5, 27)], fill=255)
    else:
        d.rectangle([S(10.5, 13.2), S(23.5, 14)], fill=255)
        d.rectangle([S(9.5, 17.6), S(24.5, 18.4)], fill=255)
    base(d, S, k, mode)


def knight(d, S, k, mode):
    if mode == 0:
        pts = [(9.5, 27), (10.2, 21.5), (13.4, 17.2), (10.4, 18.2), (7.3, 20.6), (4.4, 18.6), (4.6, 15.4),
               (9, 9.3), (13.2, 5.6), (14.6, 2.2), (17.6, 4.8), (22, 7.2), (25.6, 12.5), (26.5, 19.5), (26, 27)]
        d.polygon([S(x, y) for x, y in pts], fill=255)
        d.ellipse([S(9.2, 8.2), S(15, 14)], fill=255)
        d.polygon([S(19, 6), S(23.5, 6.5), S(21, 3), ], fill=255)  # far ear
    else:
        d.ellipse([S(11.6, 8.6), S(14.2, 11.2)], fill=255)          # eye
        d.ellipse([S(5.4, 16.2), S(6.8, 17.6)], fill=255)           # nostril
        for i in range(4):                                          # mane strokes
            y = 8 + i * 3.4
            d.line([S(22.2 - i * 0.3, y), S(24.6 + i * 0.1, y + 2.3)], fill=255, width=int(0.9 * k * SS))
        d.line([S(8.8, 20.6), S(6.2, 19.4)], fill=255, width=int(0.8 * k * SS))   # mouth
    base(d, S, k, mode)


PIECES = [pawn, knight, bishop, rook, queen, king]
NAMES = ["PAWN", "KNIGHT", "BISHOP", "ROOK", "QUEEN", "KING"]


def build():
    big, med = [], []
    for fn in PIECES:
        body, detail = raster(fn, 36, 1.0, 1.0, 1.0)
        big.append(compose(body, detail, True))
        mb, md = raster(fn, 24, 22 / 34, 1.0, 1.0)
        med.append(compose(mb, md, True, w=1))
    return big, med


def emit(big, med, path):
    out = ["// Generated by tools/make_glyphs.py - do not edit.",
           "// One byte per pixel, row by row: b'0' clear, b'1' outline, b'2' body, b'3' shade, b'4' light, b'5' detail.", ""]
    for kind, items, n in (("BIG", big, 36), ("MED", med, 24)):
        for name, idx in zip(NAMES, items):
            s = "".join("".join(str(v) for v in row) for row in idx)
            out.append(f"pub static {kind}_{name}: [u8; {n * n}] = *b\"{s}\";")
        out.append("")
    open(path, "w").write("\n".join(out))


def sheet(big, med, path):
    pal = {0: (70, 50, 30), 1: (20, 20, 20), 2: (245, 245, 240), 3: (195, 195, 190), 4: (255, 255, 255), 5: (30, 30, 30)}
    palb = {0: (70, 50, 30), 1: (0, 0, 0), 2: (72, 72, 78), 3: (42, 42, 46), 4: (118, 118, 126), 5: (205, 205, 205)}
    Z = 5
    im = Image.new("RGB", (6 * 36 * Z + 70, 2 * 36 * Z + 24 * Z + 40), (70, 50, 30))
    for i, a in enumerate(big):
        for j, p in enumerate((pal, palb)):
            tile = Image.new("RGB", (36, 36))
            tile.putdata([p[v] for v in a.flatten()])
            im.paste(tile.resize((36 * Z, 36 * Z), Image.NEAREST), (10 + i * (36 * Z + 10), 10 + j * (36 * Z + 6)))
    for i, a in enumerate(med):
        tile = Image.new("RGB", (24, 24))
        tile.putdata([pal[v] for v in a.flatten()])
        im.paste(tile.resize((24 * Z, 24 * Z), Image.NEAREST), (10 + i * (24 * Z + 10), 2 * 36 * Z + 30))
    im.save(path)


if __name__ == "__main__":
    big, med = build()
    emit(big, med, "src/glyph_data.rs")
    if len(sys.argv) > 1:
        sheet(big, med, sys.argv[1])
