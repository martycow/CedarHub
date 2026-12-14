#!/usr/bin/env python3
"""Build the proportional Cedar Pixel menu faces from the bundled MIT Departure Mono.

Run with fontTools installed. No system fonts, network or rasterizer are needed.
Small copy uses a 14-pixel strike. Menu text gets a taller x-height and its own
16-pixel strike with two weights. All advances are whole pixels at native sizes.
"""
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

from importlib.util import module_from_spec, spec_from_file_location

spec = spec_from_file_location("display", Path(__file__).with_name("make-display-font.py"))
display = module_from_spec(spec)
spec.loader.exec_module(display)

# Shorter serifs and open counters keep adjacent letters apart on a proportional grid.
# Rows run down from the top. Descenders go below the baseline.
FORMS = {
    "i": (0, "1 0 1 1 1 1 1 1"),
    "j": (-2, "001 000 001 001 001 001 001 001 101 010"),
    "l": (0, "1 1 1 1 1 1 1 1"),
    "r": (0, "1011 1100 1000 1000 1000 1000"),
    "t": (0, "0100 0100 1111 0100 0100 0100 0100 0011"),
    "f": (0, "0011 0100 1111 0100 0100 0100 0100 0100"),
    "I": (0, "111 010 010 010 010 010 010 111"),
    "1": (0, "0010 0110 1010 0010 0010 0010 0010 1111"),
    "а": (0, "01110 00001 01111 10001 10011 01101"),
    "0": (0, "01110 10001 10001 10001 10001 10001 10001 01110"),
}
FORMS["a"] = FORMS["а"]


OVERRIDES = {display.chosen[ord(c)]: v for c, v in FORMS.items()}


def shape(name, bold, small):
    if name in OVERRIDES:
        low, glyph = OVERRIDES[name]
        rows = [[v == "1" for v in line] for line in reversed(glyph.split())]
    else:
        rows, low = display.grid(name)
    if not rows:
        return [], 0
    width = len(rows[0])
    if small:
        # Add one scanline through the letter body, keeping dots and serifs clear.
        small_rows = [r for y, r in enumerate(rows, low) for _ in range(2 if y == 1 else 1)]
        return small_rows, low + int(low > 1)
    # Keep the baseline fixed, expand the insides of bowls, leave horizontals thin.
    tall = []
    for y, row in enumerate(rows, low):
        tall.append(row.copy())
        if y in (-2, 1, 4):
            tall.append(row.copy())
    rows = tall
    low += sum(y < low for y in (1, 4)) - int(low <= -2)
    if bold:
        rows = display.heavier(rows)
    # Both weights have similar advances so a selection does not move its neighbours.
    if width >= 4 and not bold:
        for x in [width // 2]:
            for row in rows:
                row.insert(x, row[x])
    if width == 1 and not bold and len(rows) > 3:
        rows = [r * 2 for r in rows]
    return rows, low


def build(weight, small=False):
    bold = weight == 600
    family = "Cedar Pixel Mini" if small else "Cedar Pixel"
    face = "SemiBold" if bold else "Regular"
    postscript = family.replace(" ", "") + "-" + face
    height, baseline = (14, 11) if small else (16, 12)
    unit = 64
    outlines, metrics = {}, {}
    for name in display.order:
        rows, low = shape(name, bold, small)
        assert not rows or all(len(r) == len(rows[0]) for r in rows), name
        pen = TTGlyphPen(None)
        for y, row in enumerate(rows, low):
            x = 0
            while x < len(row):
                if not row[x]:
                    x += 1
                    continue
                end = x + 1
                while end < len(row) and row[end]:
                    end += 1
                left, right = x * unit, end * unit
                bottom, top = y * unit, (y + 1) * unit
                pen.moveTo((left, bottom))
                pen.lineTo((left, top))
                pen.lineTo((right, top))
                pen.lineTo((right, bottom))
                pen.closePath()
                x = end
        gap = 2
        width = (len(rows[0]) + gap) if rows else (4 if small else 5)
        outlines[name], metrics[name] = pen.glyph(), (width * unit, 0)
    builder = FontBuilder(height * unit, isTTF=True)
    builder.setupGlyphOrder(display.order)
    builder.setupCharacterMap(display.chosen)
    builder.setupGlyf(outlines)
    builder.setupHorizontalMetrics(metrics)
    ascent, descent = baseline * unit, (baseline - height) * unit
    builder.setupHorizontalHeader(ascent=ascent, descent=descent)
    builder.setupNameTable({
        "familyName": family, "styleName": face, "uniqueFontIdentifier": postscript,
        "fullName": family + " " + face, "psName": postscript, "version": "Version 1.0",
        "copyright": "Derived from Departure Mono, Copyright (c) 2024 Helena Zhang & Tobias Fried",
        "licenseDescription": "MIT License. See DepartureMono-LICENSE.txt.",
    })
    builder.setupOS2(sTypoAscender=ascent, sTypoDescender=descent,
                     usWinAscent=ascent + 2 * unit, usWinDescent=-descent + unit,
                     usWeightClass=weight)
    builder.setupPost()
    builder.font["head"].created = builder.font["head"].modified = display.source["head"].created
    builder.font.recalcTimestamp = False
    builder.save(display.FONTS / (postscript + ".ttf"))


if __name__ == "__main__":
    build(400)
    build(600)
    build(400, small=True)
