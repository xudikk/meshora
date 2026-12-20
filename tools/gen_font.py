#!/usr/bin/env python3
"""Flatten a font's glyph outlines into src/font/inter_bold.bin for the text() shape.

Usage: python tools/gen_font.py path/to/Inter-Bold.otf
Needs fontTools (pip install fonttools). The font is Inter (SIL Open Font License 1.1,
see src/font/OFL.txt); the .bin keeps that licence.
Format (little endian): u16 units_per_em, i16 ascender, u16 glyph_count, then per glyph:
u32 codepoint, i16 advance, u16 contour_count, per contour u16 point_count and i16 x, y pairs.
"""
import struct, sys
from fontTools.ttLib import TTFont
from fontTools.pens.basePen import BasePen

CHARS = [chr(c) for c in range(32, 127)]
CHARS += list("‘’“”ʻ«»–—…•·°×÷±№€£¥₽₸©®™§¶")
CHARS += [chr(c) for c in range(0x410, 0x450)] + list("ЁёЎўҚқҒғҲҳ")
CHARS += list("ÀÁÂÄÇÈÉÊËÌÍÎÏÑÒÓÔÖÙÚÛÜàáâäçèéêëìíîïñòóôöùúûüŞşĞğİıÖöÜü")


class Flat(BasePen):
    def __init__(self, gs):
        super().__init__(gs)
        self.contours, self.cur = [], []

    def _moveTo(self, p):
        self.cur = [p]

    def _lineTo(self, p):
        self.cur.append(p)

    def _curveToOne(self, p1, p2, p3):
        p0 = self.cur[-1]
        n = max(3, min(14, int((abs(p3[0] - p0[0]) + abs(p3[1] - p0[1])) / 45)))
        for i in range(1, n + 1):
            t = i / n
            a = (1 - t) ** 3; b = 3 * (1 - t) ** 2 * t; c = 3 * (1 - t) * t * t; d = t ** 3
            self.cur.append((a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0], a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1]))

    def _qCurveToOne(self, p1, p2):
        p0 = self.cur[-1]
        n = max(3, min(12, int((abs(p2[0] - p0[0]) + abs(p2[1] - p0[1])) / 45)))
        for i in range(1, n + 1):
            t = i / n
            self.cur.append(((1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * p1[0] + t * t * p2[0], (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * p1[1] + t * t * p2[1]))

    def _closePath(self):
        pts = [(round(x), round(y)) for x, y in self.cur]
        clean = [p for i, p in enumerate(pts) if i == 0 or p != pts[i - 1]]
        if len(clean) > 1 and clean[0] == clean[-1]:
            clean.pop()
        if len(clean) >= 3:
            self.contours.append(clean)
        self.cur = []

    _endPath = _closePath


def main():
    f = TTFont(sys.argv[1])
    cmap = f.getBestCmap()
    gs = f.getGlyphSet()
    upm = f["head"].unitsPerEm
    asc = f["hhea"].ascent
    out = []
    for ch in dict.fromkeys(CHARS):
        g = cmap.get(ord(ch))
        if not g:
            continue
        pen = Flat(gs)
        gs[g].draw(pen)
        out.append((ord(ch), gs[g].width, pen.contours))
    b = bytearray(struct.pack("<HhH", upm, asc, len(out)))
    for cp, adv, cs in out:
        b += struct.pack("<IhH", cp, adv, len(cs))
        for c in cs:
            b += struct.pack("<H", len(c))
            for x, y in c:
                b += struct.pack("<hh", x, y)
    open("src/font/inter_bold.bin", "wb").write(b)
    print(len(out), "glyphs,", len(b), "bytes")


main()
