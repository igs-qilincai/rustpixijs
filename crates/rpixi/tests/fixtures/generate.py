"""Writes the images and fonts of this directory. Needs Pillow, fontTools and brotli: python3 generate.py

The fonts are a compressed copy of one in crates/rpixi-text/tests/fonts, where its license is.
Variants with color profiles, orientations and the like are made by tests/assets/files.rs.

The expected colors in tests/assets/images.rs were read from Chrome, so they have to be measured again
if an image changes: node tests/visual/run.mjs test -p rpixi --test assets -- images
"""

import os
import struct
import zlib

from fontTools.ttLib import TTFont
from PIL import Image

os.chdir(os.path.dirname(os.path.abspath(__file__)))


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def png(name, width, height, rows):
    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    pixels = zlib.compress(b"".join(b"\0" + row for row in rows), 9)
    with open(name, "wb") as file:
        file.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header))
        file.write(chunk(b"IDAT", pixels) + chunk(b"IEND", b""))


# A swatch with four rows of opaque colors and four with less and less alpha.
SIZE = 8
swatch = [
    bytes(
        value
        for x in range(SIZE)
        for value in (x * 36, 255 - y * 30, (x * y * 23) % 256, 255 if y < 4 else 230 - y * 25)
    )
    for y in range(SIZE)
]
png("swatch.png", SIZE, SIZE, swatch)

# 26 x 37 like the first picture of most PixiJS examples, with a transparent border.
picture = [
    bytes(
        value
        for x in range(26)
        for value in ((x * 9, y * 6, 128, 255) if 2 <= x < 24 and 2 <= y < 35 else (0, 0, 0, 0))
    )
    for y in range(37)
]
png("picture.png", 26, 37, picture)

photo = Image.new("RGB", (24, 16))
photo.putdata([(x * 10, y * 15, 200 - x * 4 - y * 3) for y in range(16) for x in range(24)])
photo.save("photo.jpg", quality=90, subsampling=2)
photo.save("photo-progressive.jpg", quality=90, subsampling=0, progressive=True)
photo.convert("L").save("photo-gray.jpg", quality=90)
photo.convert("CMYK").save("photo-cmyk.jpg", quality=90)
photo.save("photo.webp", quality=80)
Image.frombytes("RGBA", (SIZE, SIZE), b"".join(swatch)).save("swatch.webp", lossless=True, exact=True)
photo.putalpha(photo.convert("L"))
photo.save("photo-alpha.webp", quality=80)

for flavor in ("woff", "woff2"):
    source = "../../../rpixi-text/tests/fonts/RpixiTestSans.ttf"
    font = TTFont(source, recalcBBoxes=False, recalcTimestamp=False)
    font.flavor = flavor
    font.save("RpixiTestSans." + flavor)
