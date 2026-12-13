#!/usr/bin/env python3
"""Draws the CedarHub app icon (the Cedar Clerk of the top bar) and packs assets/icon/CedarHub.icns.

The sprite is assets/icon/logo.txt, a letter per pixel; the app draws the same file. Run this
only when it changes; the .icns file is checked in. Needs macOS (sips, iconutil).
"""
import struct, subprocess, sys, tempfile, zlib
from pathlib import Path

ICONS = Path(__file__).resolve().parent.parent / "assets" / "icon"
# The colours of the letters on paper. The top bar draws them lighter (LOGO_COLORS in src/ui/icons.rs).
COLORS = {"K": 0x0A2118, "D": 0x143324, "M": 0x24553A, "L": 0x4A8A5A, "R": 0xD95B48, "r": 0xA33B32, "o": 0xF49A7C}
PAPER, SHADE, EDGE, LIGHT = 0xFFF6E8, 0xEBD9BD, 0x143324, 0xFFFFFF
SIZE, CELL, GRID = 1024, 25, 40  # a 40 x 40 pixel grid with 12 px to spare on every side

def draw():
    px = [[(0, 0, 0, 0)] * SIZE for _ in range(SIZE)]
    def rect(x, y, w, h, c):
        c = (c >> 16, c >> 8 & 255, c & 255, 255)
        x, y = 12 + x * CELL, 12 + y * CELL
        for yy in range(y, y + h * CELL):
            px[yy][x:x + w * CELL] = [c] * (w * CELL)
    # A tile with stepped corners: edge, paper, a lit top and a shaded bottom.
    a, n = 3, GRID - 6
    def tile(a, n, c):
        for inset, rows in ((3, 1), (2, 1), (1, 1)):
            y = 3 - inset
            rect(a + inset, a + y, n - 2 * inset, rows, c)
            rect(a + inset, a + n - 1 - y, n - 2 * inset, rows, c)
        rect(a, a + 3, n, n - 6, c)
    tile(a, n, EDGE)
    tile(a + 1, n - 2, SHADE)
    for inset, y in ((3, 0), (2, 1), (1, 2)):
        rect(a + 1 + inset, a + 1 + y, n - 2 - 2 * inset, 1, PAPER)
    rect(a + 1, a + 4, n - 2, n - 10, PAPER)
    rect(a + 4, a + 1, n - 8, 1, LIGHT)
    rows = (ICONS / "logo.txt").read_text().split()
    ox, oy = (GRID - len(rows[0])) // 2, (GRID - len(rows)) // 2
    for y, row in enumerate(rows):
        for x, letter in enumerate(row):
            if letter != ".":
                rect(ox + x, oy + y, 1, 1, COLORS[letter])
    return px

def png(px):
    raw = b"".join(b"\x00" + bytes(v for p in row for v in p) for row in px)
    chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")

def main():
    out = ICONS / "CedarHub.icns"
    with tempfile.TemporaryDirectory() as tmp:
        base, iconset = Path(tmp) / "icon.png", Path(tmp) / "CedarHub.iconset"
        base.write_bytes(png(draw()))
        iconset.mkdir()
        for size in (16, 32, 128, 256, 512):
            for scale in (1, 2):
                name = f"icon_{size}x{size}{'@2x' if scale == 2 else ''}.png"
                subprocess.run(["sips", "-z", str(size * scale), str(size * scale), str(base), "--out", str(iconset / name)], check=True, capture_output=True)
        subprocess.run(["iconutil", "-c", "icns", str(iconset), "-o", str(out)], check=True)
    print(out)

if __name__ == "__main__":
    sys.exit(main())
