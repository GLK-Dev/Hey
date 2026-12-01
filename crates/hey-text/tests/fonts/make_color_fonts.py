# Copyright (c) Vitaly Golik (mjojo)

"""Builds the tiny colour-font fixtures used by tests/color.rs.

Run with fontTools and Pillow installed: `python make_color_fonts.py`. Every font has
1000 units per em and these glyphs:

- `sq`   a square from (100, 0) to (900, 800)
- `left` the left half of `sq`, from (100, 0) to (500, 800)

`A` (cmap U+0041) is the colour glyph in each font; its plain outline is `sq`.

- color-v0.ttf    COLR v0: red `sq`, then half-transparent blue `left` on top.
- color-v1.ttf    COLR v1: `A` is `sq` filled with a linear gradient, red at x=100 to blue at
                  x=900; `B` is a SRC_IN composite of a blue `sq` over a red `left`, so only
                  the left half is drawn, in blue.
- color-sbix.ttf  sbix strike at 100 ppem: an 80x80 PNG, green with a red top-left quadrant,
                  placed 10 px right of the origin.
"""

import io
import os

from fontTools.colorLib.builder import buildCOLR, buildCPAL
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import newTable
from fontTools.ttLib.tables import otTables as ot
from fontTools.ttLib.tables.sbixGlyph import Glyph as SbixGlyph
from fontTools.ttLib.tables.sbixStrike import Strike
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))


def rect(x0, y0, x1, y1):
    pen = TTGlyphPen(None)
    pen.moveTo((x0, y0))
    pen.lineTo((x0, y1))
    pen.lineTo((x1, y1))
    pen.lineTo((x1, y0))
    pen.closePath()
    return pen.glyph()


def base(name, extra_cmap=None):
    order = [".notdef", "A", "B", "sq", "left"]
    fb = FontBuilder(1000, isTTF=True)
    fb.setupGlyphOrder(order)
    cmap = {0x41: "A", 0x42: "B"}
    fb.setupCharacterMap(cmap)
    empty = TTGlyphPen(None).glyph()
    fb.setupGlyf(
        {
            ".notdef": empty,
            "A": rect(100, 0, 900, 800),
            "B": rect(100, 0, 900, 800),
            "sq": rect(100, 0, 900, 800),
            "left": rect(100, 0, 500, 800),
        }
    )
    fb.setupHorizontalMetrics({g: (1000, 0 if g == ".notdef" else 100) for g in order})
    fb.setupHorizontalHeader(ascent=800, descent=-200)
    fb.setupNameTable({"familyName": name, "styleName": "Regular"})
    fb.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200)
    fb.setupPost()
    return fb


def save(fb, file):
    fb.save(os.path.join(HERE, file))
    print("wrote", file)


def v0():
    fb = base("Hey Color V0")
    # Palette 0: red, half-transparent blue (RGBA floats).
    fb.font["CPAL"] = buildCPAL([[(1, 0, 0, 1), (0, 0, 1, 0.5)]])
    fb.font["COLR"] = buildCOLR({"A": [("sq", 0), ("left", 1)]}, version=0)
    save(fb, "color-v0.ttf")


def v1():
    fb = base("Hey Color V1")
    fb.font["CPAL"] = buildCPAL([[(1, 0, 0, 1), (0, 0, 1, 1)]])
    gradient = {
        "Format": ot.PaintFormat.PaintGlyph,
        "Glyph": "sq",
        "Paint": {
            "Format": ot.PaintFormat.PaintLinearGradient,
            "ColorLine": {
                "Extend": "pad",
                "ColorStop": [
                    {"StopOffset": 0.0, "PaletteIndex": 0, "Alpha": 1.0},
                    {"StopOffset": 1.0, "PaletteIndex": 1, "Alpha": 1.0},
                ],
            },
            "x0": 100,
            "y0": 0,
            "x1": 900,
            "y1": 0,
            "x2": 100,
            "y2": 100,
        },
    }
    composite = {
        "Format": ot.PaintFormat.PaintComposite,
        "SourcePaint": {
            "Format": ot.PaintFormat.PaintGlyph,
            "Glyph": "sq",
            "Paint": {"Format": ot.PaintFormat.PaintSolid, "PaletteIndex": 1, "Alpha": 1.0},
        },
        "CompositeMode": "src_in",
        "BackdropPaint": {
            "Format": ot.PaintFormat.PaintGlyph,
            "Glyph": "left",
            "Paint": {"Format": ot.PaintFormat.PaintSolid, "PaletteIndex": 0, "Alpha": 1.0},
        },
    }
    fb.font["COLR"] = buildCOLR({"A": gradient, "B": composite}, version=1)
    save(fb, "color-v1.ttf")


def sbix():
    fb = base("Hey Color Sbix")
    img = Image.new("RGBA", (80, 80), (0, 255, 0, 255))
    img.paste((255, 0, 0, 255), (0, 0, 40, 40))
    png = io.BytesIO()
    img.save(png, "PNG")
    table = newTable("sbix")
    table.version = 1
    table.flags = 1
    strike = Strike(ppem=100, resolution=72)
    strike.glyphs["A"] = SbixGlyph(
        glyphName="A", graphicType="png ", imageData=png.getvalue(), originOffsetX=10, originOffsetY=0
    )
    table.strikes[100] = strike
    fb.font["sbix"] = table
    save(fb, "color-sbix.ttf")


if __name__ == "__main__":
    v0()
    v1()
    sbix()
