#!/usr/bin/env python3
"""Makes assets/fonts/CedarDisplay.ttf, the heavy pixel font of CedarHub's titles.

Every glyph of Departure Mono (its licence is beside it in assets/fonts) is read as a grid of
font pixels and drawn one pixel heavier to the right, on its own width instead of a fixed one.
A gap between two stems that this would close is made a pixel wider first. Latin and Cyrillic
only.

It is named as the bold face of Departure Mono: a text field takes two families only, and so
a field can hold titles in this face and tables in the regular one.

Needs fontTools; run it only when the font has to change:
    uv run --with fonttools python scripts/make-display-font.py
"""
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.recordingPen import RecordingPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont

FONTS = Path(__file__).resolve().parent.parent / "assets" / "fonts"
PIXEL = 50  # font units; the em is 11 of them
RANGES = [(0x20, 0x7E), (0xA0, 0x17F), (0x400, 0x45F), (0x490, 0x491), (0x2010, 0x2026), (0x20AC, 0x20AC), (0x2116, 0x2116), (0x2190, 0x2193)]

source = TTFont(FONTS / "DepartureMono-Regular.otf")
glyphs, cmap = source.getGlyphSet(), source.getBestCmap()
chosen = {code: name for code, name in cmap.items() if any(a <= code <= b for a, b in RANGES)}
order = [".notdef"] + sorted(set(chosen.values()) - {".notdef"})



def grid(name):
    """The glyph as rows of pixels (bottom first), and the pixel its first row stands on."""
    pen = RecordingPen()
    glyphs[name].draw(pen)
    edges, start, at = [], None, None
    for op, args in pen.value:
        if op == "moveTo":
            start = at = args[0]
        elif op == "lineTo":
            edges.append((at, args[0]))
            at = args[0]
        elif op == "closePath":
            edges.append((at, start))
        else:
            raise SystemExit(f"{name}: not drawn of straight lines")
    sides = [(a[0], min(a[1], b[1]), max(a[1], b[1]), 1 if b[1] > a[1] else -1) for a, b in edges if a[0] == b[0] and a[1] != b[1]]
    if not sides:
        return [], 0
    low, high = min(s[1] for s in sides), max(s[2] for s in sides)
    left, right = min(s[0] for s in sides), max(s[0] for s in sides)
    inside = lambda x, y: sum(way for sx, a, b, way in sides if sx < x and a < y < b) != 0
    rows = [[inside(x + PIXEL / 2, y + PIXEL / 2) for x in range(int(left), int(right), PIXEL)] for y in range(int(low), int(high), PIXEL)]
    return rows, round(low / PIXEL)


def heavier(rows):
    width = len(rows[0])
    for x in range(width - 2, 0, -1):
        # Rows where a gap of one pixel stands between two stems, one over another.
        run = best = 0
        for row in rows:
            run = run + 1 if row[x - 1] and not row[x] and row[x + 1] else 0
            best = max(best, run)
        if best >= 2:
            for row in rows:
                row.insert(x, row[x])
    return [[a or b for a, b in zip(row + [False], [False] + row)] for row in rows]


if __name__ == "__main__":
    outlines, metrics = {}, {}
    for name in order:
        rows, low = grid(name)
        pen = TTGlyphPen(None)
        if not rows:
            outlines[name], metrics[name] = pen.glyph(), (4 * PIXEL, 0)
            continue
        rows = heavier(rows)
        for y, row in enumerate(rows):
            x = 0
            while x < len(row):
                end = x
                while end < len(row) and row[end]:
                    end += 1
                if end > x:
                    (a, b), (c, d) = ((x + 1) * PIXEL, (end + 1) * PIXEL), ((low + y) * PIXEL, (low + y + 1) * PIXEL)
                    pen.moveTo((a, c)); pen.lineTo((a, d)); pen.lineTo((b, d)); pen.lineTo((b, c)); pen.closePath()
                x = end + 1
        outlines[name] = pen.glyph()
        metrics[name] = ((len(rows[0]) + 2) * PIXEL, PIXEL)

    font = FontBuilder(source["head"].unitsPerEm, isTTF=True)
    font.setupGlyphOrder(order)
    font.setupCharacterMap(chosen)
    font.setupGlyf(outlines)
    font.setupHorizontalMetrics(metrics)
    font.setupHorizontalHeader(ascent=source["hhea"].ascent, descent=source["hhea"].descent)
    font.setupNameTable({
        "familyName": "Departure Mono", "styleName": "Bold", "uniqueFontIdentifier": "CedarDisplay-Bold", "fullName": "Cedar Display",
        "psName": "CedarDisplay-Bold", "version": "Version 1.0", "copyright": "Made from Departure Mono, Copyright (c) 2024 Helena Zhang & Tobias Fried",
        "licenseDescription": source["name"].getDebugName(13) or "", "licenseInfoURL": source["name"].getDebugName(14) or "",
    })
    font.setupOS2(sTypoAscender=source["hhea"].ascent, sTypoDescender=source["hhea"].descent, usWinAscent=source["hhea"].ascent + 100, usWinDescent=-source["hhea"].descent, usWeightClass=700, fsSelection=0x20)
    font.font["head"].macStyle = 1
    font.setupPost()
    font.save(FONTS / "CedarDisplay.ttf")
    print(f"{len(order)} glyphs")
