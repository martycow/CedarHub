#!/usr/bin/env python3
"""Draws the CedarHub app icon (the pixel cedar of the top bar) and packs assets/icon/CedarHub.icns.

Run it only when the icon changes; the .icns file is checked in. Needs macOS (sips, iconutil).
"""
import struct, subprocess, sys, tempfile, zlib
from pathlib import Path

# The TREE path of src/ui/icons.rs on its 11 x 8 grid: (x, y, width) rows of one pixel height.
TREE = [(5, 0, 1), (4, 1, 3), (3, 2, 5), (4, 3, 3), (2, 4, 7), (1, 5, 9), (4, 6, 3), (4, 7, 3)]
BG, FRAME, LEAF, TRUNK = (0x16, 0x29, 0x2A), (0x8F, 0xC3, 0xA6), (0x8F, 0xC3, 0xA6), (0xB8, 0x45, 0x1E)
SIZE, CELL = 1024, 64  # a 16 x 16 pixel grid

def draw():
    px = [[(0, 0, 0, 0)] * SIZE for _ in range(SIZE)]
    def rect(x, y, w, h, c):
        for yy in range(y, y + h):
            px[yy][x:x + w] = [c + (255,)] * w
    m = CELL  # one cell of clear margin, as macOS icons have
    rect(m, m, SIZE - 2 * m, SIZE - 2 * m, FRAME)
    rect(m + CELL // 2, m + CELL // 2, SIZE - 3 * m, SIZE - 3 * m, BG)
    ox, oy = (SIZE - 11 * CELL) // 2, (SIZE - 8 * CELL) // 2
    for x, y, w in TREE:
        rect(ox + x * CELL, oy + y * CELL, w * CELL, CELL, TRUNK if y >= 6 else LEAF)
    return px

def png(px):
    raw = b"".join(b"\x00" + bytes(v for p in row for v in p) for row in px)
    chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")

def main():
    out = Path(__file__).resolve().parent.parent / "assets" / "icon" / "CedarHub.icns"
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
