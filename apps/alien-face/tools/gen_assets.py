#!/usr/bin/env python3
"""Generate src/assets.gen.rs for alien-face from art/raw/*.png and a system font.

The reference Omnitrix mask is used at its native 466x466 scale, clipped to the
safe circle. Silhouettes become 1-bit masks fitted in ALIEN_BOX and clipped to
the figure and safe circle, RLE-encoded as horizontal spans (one u32 per span:
y<<18 | x<<9 | w). Clock digits are baked the same way, relative to their cell.

Run from the crate directory:  python3 tools/gen_assets.py
"""
import os
import sys
from collections import deque

import numpy as np
from PIL import Image, ImageDraw, ImageFont

S = 466
CX = CY = 233
SAFE_RADIUS = 228

ALIEN_BOX = (140, 140)   # max w, h of the silhouette, clipped to the hourglass
ALIEN_CENTER = (CX, CY)
TIME_H = 57              # digit glyph height
DIGIT_ADV = 37
COLON_ADV = 18
TIME_Y = 74
TIME_LEN = 4 * DIGIT_ADV + COLON_ADV  # "HH:MM" width

NAMES = ['heatblast', 'wildmutt', 'diamondhead', 'xlr8', 'grey-matter',
         'four-arms', 'stinkfly', 'ripjaws', 'upgrade', 'ghostfreak']

FONTS = [
    '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf',
    '/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf',
]


def load_font(size):
    for f in FONTS:
        if os.path.exists(f):
            return ImageFont.truetype(f, size)
    raise SystemExit('no bold font found in ' + ', '.join(FONTS))


def keep_big_components(mask, min_share=0.03):
    h, w = mask.shape
    seen = np.zeros_like(mask, dtype=bool)
    comps = []
    for y in range(h):
        for x in range(w):
            if mask[y, x] and not seen[y, x]:
                q = deque([(y, x)])
                seen[y, x] = True
                pts = []
                while q:
                    cy, cxx = q.popleft()
                    pts.append((cy, cxx))
                    for dy, dx in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                        ny, nx = cy + dy, cxx + dx
                        if 0 <= ny < h and 0 <= nx < w and mask[ny, nx] and not seen[ny, nx]:
                            seen[ny, nx] = True
                            q.append((ny, nx))
                comps.append(pts)
    out = np.zeros_like(mask, dtype=bool)
    if comps:
        comps.sort(key=len, reverse=True)
        big = len(comps[0])
        for c in comps:
            if len(c) >= max(min_share * big, 40):
                ys = [p[0] for p in c]
                xs = [p[1] for p in c]
                out[ys, xs] = True
    return out


def figure_mask():
    """Reference Omnitrix hourglass silhouette at native 466x466 scale, clipped to the safe circle."""
    im = Image.open('art/ref/omnitrix.png').convert('RGB')
    a = np.array(im)
    canvas = (a[..., 1] > 100) & (a[..., 0] < 200)
    yy, xx = np.mgrid[0:S, 0:S]
    canvas &= (xx - CX) ** 2 + (yy - CY) ** 2 <= SAFE_RADIUS ** 2
    return canvas


def silhouette(name, figure):
    im = Image.open(f'art/raw/{name}.png').convert('RGBA')
    a = np.array(im)[..., 3] > 128
    a = keep_big_components(a)
    ys, xs = np.where(a)
    src = Image.fromarray((a[ys.min():ys.max() + 1, xs.min():xs.max() + 1] * 255).astype('uint8'), 'L')
    w, h = src.size
    sc = min(ALIEN_BOX[0] / w, ALIEN_BOX[1] / h)
    nw, nh = max(1, round(w * sc)), max(1, round(h * sc))
    res = src.resize((nw, nh), Image.LANCZOS).point(lambda v: 255 if v > 110 else 0)
    canvas = np.zeros((S, S), dtype=bool)
    x0 = ALIEN_CENTER[0] - nw // 2
    y0 = ALIEN_CENTER[1] - nh // 2
    canvas[y0:y0 + nh, x0:x0 + nw] = np.array(res) > 127
    yy, xx = np.mgrid[0:S, 0:S]
    canvas &= (xx - CX) ** 2 + (yy - CY) ** 2 <= SAFE_RADIUS ** 2
    canvas &= figure  # only pixels inside the Omnitrix hourglass remain
    return canvas


def runs(mask):
    """Horizontal spans from a boolean mask, as (y, x, w)."""
    out = []
    h, w = mask.shape
    for y in range(h):
        row = mask[y]
        x = 0
        while x < w:
            if row[x]:
                x1 = x
                while x1 < w and row[x1]:
                    x1 += 1
                out.append((y, x, x1 - x))
                x = x1
            else:
                x += 1
    return out


def pack(rs):
    out = []
    for y, x, w in rs:
        assert 0 <= y <= 511 and 0 <= x <= 511 and 0 <= w <= 511, (y, x, w)
        out.append((y << 18) | (x << 9) | w)
    return out


def glyphs():
    """Digits 0..9 in a fixed-advance cell plus the colon, aligned on one baseline."""
    # pick the font size whose "0" cap height is TIME_H
    size = int(TIME_H * 1.4)
    for _ in range(20):
        font = load_font(size)
        l, t, r, b = font.getbbox('0')
        h = b - t
        if abs(h - TIME_H) <= 1:
            break
        size = max(8, round(size * TIME_H / max(1, h)))
    font = load_font(size)
    cells = {}
    for ch in '0123456789':
        l, t, r, b = font.getbbox(ch)
        cells[ch] = (l, t, r, b)
    top = min(v[1] for v in cells.values())
    bot = max(v[3] for v in cells.values())
    band_h = bot - top
    out = {}
    for ch, (l, t, r, b) in cells.items():
        adv = DIGIT_ADV
        img = Image.new('L', (adv, band_h), 0)
        d = ImageDraw.Draw(img)
        # centre the glyph inside its cell horizontally
        gw = r - l
        d.text(((adv - gw) // 2 - l, -top), ch, font=font, fill=255)
        out[ch] = np.array(img) > 127
    # colon: same font, dots centred in a narrow cell
    l, t, r, b = font.getbbox(':')
    img = Image.new('L', (COLON_ADV, band_h), 0)
    d = ImageDraw.Draw(img)
    gw = r - l
    d.text(((COLON_ADV - gw) // 2 - l, -top), ':', font=font, fill=255)
    out[':'] = np.array(img) > 127
    return out, band_h


def rust_runs(name, packed, per_line=8):
    lines = []
    for i in range(0, len(packed), per_line):
        lines.append('    ' + ', '.join(f'0x{v:08x}' for v in packed[i:i + per_line]) + ',')
    body = '\n'.join(lines)
    return f'pub static {name}: [u32; {len(packed)}] = [\n{body}\n];\n'


def main():
    # --- figure
    fig = figure_mask()
    fig_runs = pack(runs(fig))
    print(f'  figure omnitrix     spans={len(fig_runs):4d} bytes={4 * len(fig_runs):6d} cover={fig.mean():.3f}')
    # --- silhouettes
    names, masks = [], []
    for n in NAMES:
        m = silhouette(n, fig)
        names.append(n)
        masks.append(m)
        rs = pack(runs(m))
        print(f'  alien {n:12s} spans={len(rs):4d} bytes={4 * len(rs):6d} cover={m.mean():.3f}')
    # --- glyphs
    gl, band_h = glyphs()
    gruns = {k: pack(runs(v)) for k, v in gl.items()}
    print('  glyphs band_h', band_h, {k: len(v) for k, v in gruns.items()})

    parts = [
        '// Generated by tools/gen_assets.py — do not edit by hand.\n',
        f'pub const FACE_W: u16 = {S};\n',
        f'pub const FACE_H: u16 = {S};\n',
        f'pub const TIME_X: i16 = {(S - TIME_LEN) // 2};\n',
        f'pub const TIME_Y: i16 = {TIME_Y};\n',
        f'pub const TIME_H: u16 = {band_h};\n',
        f'pub const DIGIT_ADV: u16 = {DIGIT_ADV};\n',
        f'pub const COLON_ADV: u16 = {COLON_ADV};\n',
        f'pub const TIME_LEN: u16 = {TIME_LEN};\n',
        f'pub const ALIEN_COUNT: usize = {len(names)};\n',
        'pub static ALIEN_NAMES: [&str; ALIEN_COUNT] = [' + ', '.join(f'"{n}"' for n in names) + '];\n',
        'pub static ALIENS: [&[u32]; ALIEN_COUNT] = [\n' +
        ''.join(f'    &ALIEN_{i},\n' for i in range(len(names))) + '];\n',
    ]
    for i, (n, rs) in enumerate(zip(names, masks)):
        parts.append(rust_runs(f'ALIEN_{i}', pack(runs(rs))))
    for i, ch in enumerate('0123456789'):
        parts.append(rust_runs(f'DIGIT_{i}', gruns[ch]))
    parts.append(rust_runs('COLON', gruns[':']))
    parts.append('pub static DIGITS: [&[u32]; 10] = [\n' +
                 ''.join(f'    &DIGIT_{i},\n' for i in range(10)) + '];\n')

    parts.append(rust_runs('FIGURE', fig_runs))
    total = (len(fig_runs) + sum(len(pack(runs(m))) for m in masks)) * 4 + sum(len(v) * 4 for v in gruns.values())
    print(f'  total span bytes: {total}')
    out = os.path.join(os.path.dirname(__file__), '..', 'src', 'assets.gen.rs')
    with open(out, 'w') as f:
        f.write(''.join(parts))
    print('wrote', os.path.normpath(out))


if __name__ == '__main__':
    main()
