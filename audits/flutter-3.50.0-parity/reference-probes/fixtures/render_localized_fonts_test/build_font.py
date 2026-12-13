"""Build a minimal, original font with observable Japanese/Chinese locl substitutions."""
from pathlib import Path

from fontTools.feaLib.builder import addOpenTypeFeaturesFromString
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen


output = Path(__file__).with_name("LocaleProbe.ttf")
order = [".notdef", "bone", "bone.ja", "bone.zh"]
advance = dict(zip(order, (500, 600, 700, 900), strict=True))
glyphs = {}
for index, name in enumerate(order):
    pen = TTGlyphPen(None)
    pen.moveTo((0, 0))
    pen.lineTo((advance[name] - 100, 0))
    pen.lineTo((advance[name] - 100, 300 + index * 100))
    pen.lineTo((0, 300 + index * 100))
    pen.closePath()
    glyphs[name] = pen.glyph()

font = FontBuilder(1000, isTTF=True)
font.setupGlyphOrder(order)
font.setupCharacterMap({0x9AA8: "bone"})
font.setupGlyf(glyphs)
font.setupHorizontalMetrics({name: (width, 0) for name, width in advance.items()})
font.setupHorizontalHeader(ascent=800, descent=-200)
font.setupNameTable({
    "familyName": "Incular Locale Probe",
    "styleName": "Regular",
    "uniqueFontIdentifier": "IncularLocaleProbe",
    "fullName": "Incular Locale Probe",
    "psName": "IncularLocaleProbe",
})
font.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200)
font.setupPost()
font.font.recalcTimestamp = False
font.font["head"].created = font.font["head"].modified = 3786912000
addOpenTypeFeaturesFromString(font.font, """
    languagesystem DFLT dflt;
    languagesystem hani dflt;
    languagesystem hani JAN;
    languagesystem hani ZHS;
    feature locl {
        script hani;
        language JAN;
        sub bone by bone.ja;
        language ZHS;
        sub bone by bone.zh;
    } locl;
""")
font.save(output)
