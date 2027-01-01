#!/usr/bin/env python3
"""Builds the test fonts in this directory. Needs fontTools 4.63 or later.

    python3 build_fonts.py generated
    python3 build_fonts.py subset --kind sans     NotoSans-Regular.ttf
    python3 build_fonts.py subset --kind hebrew   NotoSansHebrew.ttf
    python3 build_fonts.py subset --kind variable InterVariable.ttf
    python3 build_fonts.py subset --kind sized    InterVariable.ttf
    python3 build_fonts.py subset --kind optical  'RobotoFlex[GRAD,opsz,slnt,wdth,wght].ttf'
    python3 build_fonts.py subset --kind tc       NotoSansTC-Regular.otf

README.md names the source files. Output depends only on the input and the fontTools version.
"""

import argparse
import colorsys
import math
import struct
import zlib
from pathlib import Path

from fontTools import subset
from fontTools.feaLib.builder import addOpenTypeFeaturesFromString
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont, newTable
from fontTools.ttLib.tables.sbixGlyph import Glyph as SbixGlyph
from fontTools.ttLib.tables.sbixStrike import Strike as SbixStrike
from fontTools.varLib import instancer

HERE = Path(__file__).resolve().parent
# 2026-01-01 in seconds since 1904, so that rebuilding does not change the files.
TIMESTAMP = 3_850_070_400

LATIN = [
    *range(0x20, 0x7F),
    *range(0xA0, 0x180),
    0x02C6, 0x02DC,
    *range(0x0300, 0x0305), 0x0308, 0x030A, 0x030C, 0x0327,
    *range(0x2000, 0x2015), *range(0x2018, 0x201F), 0x2020, 0x2022, 0x2026,
    0x2030, 0x2039, 0x203A, 0x205F, 0x20AC, 0x2122, 0x2212,
]

# Traditional Chinese text of the kind used in game interfaces, for the subset of a real font.
TC_PUNCTUATION = [0x3000, *range(0x3001, 0x3004), *range(0x3008, 0x3012), 0x3014, 0x3015,
                  0x2014, 0x2026, 0x00B7, *range(0xFF01, 0xFF5F)]


def listed_characters():
    text = (HERE / "characters-tc.txt").read_text(encoding="utf-8")
    return [ord(character) for character in text if character != "\n"]


SUBSETS = {
    "sans": ("Rpixi Test Sans", LATIN),
    "hebrew": ("Rpixi Test Hebrew", [0x20, *range(0x05B0, 0x05C8), *range(0x05D0, 0x05EB)]),
    "variable": ("Rpixi Test Variable", [*range(0x20, 0x7F), 0xC9, 0xC5]),
    "sized": ("Rpixi Test Sized", [*range(0x20, 0x7F), 0xC9, 0xC5]),
    "optical": ("Rpixi Test Optical", [*range(0x20, 0x7F), 0xC9, 0xC5, 0x0301, 0x0308, 0x030A]),
    # 0xC9 and 0xC5 are among the characters that define ascent and descent.
    "tc": ("Rpixi Test TC", [*range(0x20, 0x7F), 0xC9, 0xC5, *TC_PUNCTUATION, *listed_characters()]),
}


def subset_font(source, kind):
    family, unicodes = SUBSETS[kind]
    options = subset.Options()
    # "halt" and "palt" matter because browsers use them to tighten full-width punctuation.
    # "rvrn" has other shapes for some weights and sizes.
    options.layout_features = ["ccmp", "kern", "liga", "mark", "mkmk", "locl", "halt", "palt", "rvrn"]
    # Vertical metrics and the signature of the original.
    options.drop_tables += ["VORG", "vhea", "vmtx", "DSIG"]
    options.hinting = False
    options.name_IDs = [0, 13, 14]
    options.name_languages = [0x409]
    options.notdef_outline = True
    options.recalc_timestamp = False
    # The other fonts keep the bounding box of their original.
    options.recalc_bounds = kind == "tc"
    font = subset.load_font(source, options)
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=unicodes)
    subsetter.subset(font)
    if "fvar" in font:
        limits = {axis.axisTag: axis.defaultValue for axis in font["fvar"].axes}
        for axis in font["fvar"].axes:
            if kind in ("variable", "sized", "optical") and axis.axisTag == "wght":
                limits["wght"] = (400, 400, 900)
            elif kind in ("sized", "optical") and axis.axisTag == "opsz":
                limits["opsz"] = (axis.minValue, axis.defaultValue, axis.maxValue)
        font = instancer.instantiateVariableFont(font, limits)
        if "STAT" in font:
            del font["STAT"]

    postscript = family.replace(" ", "")
    names = font["name"]
    for name_id, value in {
        1: family,
        2: "Regular",
        3: f"{postscript}-Regular",
        4: f"{family} Regular",
        5: "Version 1.000",
        6: f"{postscript}-Regular",
    }.items():
        names.setName(value, name_id, 3, 1, 0x409)
    if "CFF " in font:
        cff = font["CFF "].cff
        cff.fontNames[0] = f"{postscript}-Regular"
        top = cff.topDictIndex[0]
        for field in ("FullName", "FamilyName", "Notice", "Copyright"):
            if hasattr(top, field):
                setattr(top, field, {"FullName": f"{family} Regular", "FamilyName": family}
                        .get(field, names.getDebugName(0)))
    extension = "otf" if "CFF " in font else "ttf"
    save(font, f"{postscript}.{extension}")


def save(font, name):
    font["head"].created = font["head"].modified = TIMESTAMP
    font.recalcTimestamp = False
    path = HERE / name
    font.save(path)
    print(f"{name}: {path.stat().st_size} bytes, {len(font.getGlyphOrder())} glyphs")


EMOJI = [0x2764, 0x1F30F, 0x1F44D, 0x1F467, 0x1F468, 0x1F469, 0x1F525, 0x1F600]
REGIONAL = [0x1F1F9, 0x1F1FC]
SKIN_TONE = 0x1F3FD
EMOJI_FEATURES = """
languagesystem DFLT dflt;
feature ccmp {
    sub u1F468 uni200D u1F469 uni200D u1F467 by family;
    sub u1F44D u1F3FD by thumb_tone;
    sub u1F1F9 u1F1FC by flag;
} ccmp;
"""


def emoji_name(code_point):
    return f"u{code_point:04X}"


def polygon(sides, radius, center=(500, 380)):
    pen = TTGlyphPen(None)
    points = [(round(center[0] + radius * math.sin(2 * math.pi * i / sides)),
               round(center[1] + radius * math.cos(2 * math.pi * i / sides)))
              for i in range(sides)]
    pen.moveTo(points[0])
    for point in points[1:]:
        pen.lineTo(point)
    pen.closePath()
    return pen.glyph()


def emoji_builder():
    bases = [emoji_name(c) for c in [*EMOJI, *REGIONAL, SKIN_TONE]] + ["family", "thumb_tone", "flag"]
    glyphs = {".notdef": TTGlyphPen(None).glyph(), "uni200D": TTGlyphPen(None).glyph(),
              "uniFE0F": TTGlyphPen(None).glyph()}
    return bases, glyphs


def emoji_cmap():
    code_points = [*EMOJI, *REGIONAL, SKIN_TONE]
    return {0x200D: "uni200D", 0xFE0F: "uniFE0F", **{c: emoji_name(c) for c in code_points}}


def emoji_advances(glyphs):
    return {name: 0 if name in ("uni200D", "uniFE0F") else 1000 for name in glyphs}


def build_color_emoji():
    """COLR version 0: a colored polygon with a smaller translucent one on top."""
    bases, glyphs = emoji_builder()
    for index, name in enumerate(bases):
        glyphs[name] = polygon(3 + index, 480)
        glyphs[f"{name}.inner"] = polygon(24, 200)
    builder = FontBuilder(1000, isTTF=True)
    builder.setupGlyphOrder(list(glyphs))
    builder.setupCharacterMap(emoji_cmap())
    builder.setupGlyf(glyphs)
    hues = [colorsys.hsv_to_rgb(i / len(bases), 0.9, 0.95) for i in range(len(bases))]
    builder.setupCPAL([[(*rgb, 1.0) for rgb in hues] + [(1.0, 1.0, 1.0, 0.75)]])
    builder.setupCOLR(
        {name: [(name, i), (f"{name}.inner", len(bases))] for i, name in enumerate(bases)},
        version=0,
    )
    addOpenTypeFeaturesFromString(builder.font, EMOJI_FEATURES)
    finish_generated(builder, "Rpixi Test Emoji", emoji_advances(glyphs))


def png(size, rgb):
    """A disc with a hard edge, half transparent on its right half."""
    rows = bytearray()
    for y in range(size):
        rows.append(0)
        for x in range(size):
            inside = (x - size / 2 + 0.5) ** 2 + (y - size / 2 + 0.5) ** 2 < (size / 2 - 1) ** 2
            alpha = 0 if not inside else 255 if x < size / 2 else 128
            rows += bytes((*rgb, alpha))

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(bytes(rows), 9)) + chunk(b"IEND", b""))


def build_bitmap_emoji():
    """The same characters as PNG strikes in an sbix table."""
    bases, glyphs = emoji_builder()
    for name in bases:
        glyphs[name] = polygon(4, 480)
    builder = FontBuilder(1000, isTTF=True)
    builder.setupGlyphOrder(list(glyphs))
    builder.setupCharacterMap(emoji_cmap())
    builder.setupGlyf(glyphs)
    addOpenTypeFeaturesFromString(builder.font, EMOJI_FEATURES)
    finish_generated(builder, "Rpixi Test Emoji Bitmap", emoji_advances(glyphs), write=False)

    table = newTable("sbix")
    table.version, table.flags = 1, 1
    for ppem in (32, 96):
        strike = SbixStrike(ppem=ppem, resolution=72)
        for index, name in enumerate(bases):
            rgb = [round(c * 255) for c in colorsys.hsv_to_rgb(index / len(bases), 0.9, 0.95)]
            strike.glyphs[name] = SbixGlyph(
                glyphName=name, graphicType="png ", imageData=png(ppem, rgb),
                originOffsetX=0, originOffsetY=round(-0.12 * ppem),
            )
        table.strikes[ppem] = strike
    builder.font["sbix"] = table
    save(builder.font, "RpixiTestEmojiBitmap.ttf")


def finish_generated(builder, family, advances, write=True):
    postscript = family.replace(" ", "")
    glyf = builder.font["glyf"]
    builder.setupHorizontalMetrics(
        {name: (advance, getattr(glyf[name], "xMin", 0) or 0) for name, advance in advances.items()}
    )
    builder.setupHorizontalHeader(ascent=880, descent=-120)
    builder.setupNameTable({
        "copyright": "Generated by build_fonts.py for the rpixi test suite",
        "familyName": family, "styleName": "Regular", "fullName": f"{family} Regular",
        "psName": f"{postscript}-Regular", "version": "Version 1.000",
        "uniqueFontIdentifier": f"{postscript}-Regular",
    }, mac=False)
    builder.setupOS2(sTypoAscender=880, sTypoDescender=-120, usWinAscent=880, usWinDescent=120,
                     fsType=0)
    builder.setupPost(keepGlyphNames=False)
    if write:
        save(builder.font, f"{postscript}.ttf")


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("generated")
    command = commands.add_parser("subset")
    command.add_argument("--kind", choices=SUBSETS, required=True)
    command.add_argument("source")
    arguments = parser.parse_args()
    if arguments.command == "generated":
        build_color_emoji()
        build_bitmap_emoji()
    else:
        subset_font(arguments.source, arguments.kind)


if __name__ == "__main__":
    main()
