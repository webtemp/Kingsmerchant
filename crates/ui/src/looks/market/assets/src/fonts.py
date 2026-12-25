import sys
from pathlib import Path

from fontTools.misc.transform import Transform
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

SRC, OUT = Path(sys.argv[1]), Path(sys.argv[2])
OUT.mkdir(parents=True, exist_ok=True)
LATIN = [*range(0x20, 0x7F), *range(0xA0, 0x180), 0x2013, 0x2014, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2026, 0x2212, 0x00D7, 0x2248, 0x2192]


def subset(font, cps):
    o = Options()
    o.layout_features = ["kern", "mark", "mkmk", "ccmp"]
    o.hinting = False
    o.name_IDs = ["*"]
    o.notdef_outline = True
    s = Subsetter(o)
    s.populate(unicodes=cps)
    s.subset(font)
    return font


def tighten(font, ascent, descent):
    for table, a, d, g in (("hhea", "ascent", "descent", "lineGap"),):
        setattr(font[table], a, ascent)
        setattr(font[table], d, descent)
        setattr(font[table], g, 0)
    o = font["OS/2"]
    o.sTypoAscender, o.sTypoDescender, o.sTypoLineGap = ascent, descent, 0
    o.usWinAscent, o.usWinDescent = ascent, -descent


def rename(font, family):
    for rec in font["name"].names:
        text = {1: family, 3: f"{family};derived", 4: family, 6: family.replace(" ", ""), 16: family}.get(rec.nameID)
        if text:
            rec.string = text


def derive(caps, small, family, out, scale, track, oldstyle, cap_track):
    a, b = TTFont(SRC / caps), TTFont(SRC / small)
    ga, gb = a.getGlyphSet(), b.getGlyphSet()
    ca, cb = a.getBestCmap(), b.getBestCmap()
    glyf, hmtx = a["glyf"], a["hmtx"]
    new = {}

    def put(cp, source, set_, tr, adv, dx=0):
        pen = TTGlyphPen(None)
        from fontTools.pens.recordingPen import DecomposingRecordingPen

        rec = DecomposingRecordingPen(set_)
        set_[source].draw(rec)
        rec.replay(TransformPen(pen, Transform(1, 0, 0, 1, dx, 0).transform(tr)))
        name = f"km{cp:04X}"
        new[name] = (cp, pen.glyph(), round(adv))

    for cp in LATIN:
        ch = chr(cp)
        up = ch.upper()
        if ch.islower() and len(up) == 1 and ord(up) in cb:
            g = cb[ord(up)]
            put(cp, g, gb, Transform(scale, 0, 0, scale, 0, 0), b["hmtx"][g][0] * scale + track, track / 2)
        elif ch.isupper() and cp in ca:
            g = ca[cp]
            put(cp, g, ga, Transform(), a["hmtx"][g][0] + cap_track, cap_track / 2)
    if oldstyle:
        cap = a["OS/2"].sCapHeight or 700
        for d in "0123456789":
            g = ca[ord(d)]
            bp = BoundsPen(ga)
            ga[g].draw(bp)
            h = bp.bounds[3]
            if d in "012":
                s = scale * cap / h * 1.0
                tr, adv = Transform(min(s * 1.1, 1), 0, 0, s, 0, 0), a["hmtx"][g][0] * min(s * 1.1, 1)
                put(ord(d), cb[ord(d)], gb, tr, b["hmtx"][cb[ord(d)]][0] * min(s * 1.1, 1))
            elif d in "34579":
                put(ord(d), g, ga, Transform(1, 0, 0, 1, 0, -(1 - scale) * cap * 0.92), a["hmtx"][g][0])
    order = a.getGlyphOrder()
    a.setGlyphOrder(order + list(new))
    for name, (cp, glyph, adv) in new.items():
        glyf.glyphs[name] = glyph
        glyph.recalcBounds(glyf)
        hmtx[name] = (adv, getattr(glyph, "xMin", 0))
        for t in a["cmap"].tables:
            if t.isUnicode():
                t.cmap[cp] = name
    a["maxp"].numGlyphs = len(a.getGlyphOrder())
    for tag in ("GPOS", "GSUB", "GDEF", "kern"):
        if tag in a:
            del a[tag]
    subset(a, LATIN)
    rename(a, family)
    tighten(a, 1000, -340)
    a.save(OUT / out)
    print(out, (OUT / out).stat().st_size, a["hhea"].ascent, a["hhea"].descent, a["head"].unitsPerEm, a["OS/2"].sCapHeight)


derive("Laila-Medium.ttf", "Laila-SemiBold.ttf", "Kingsmerchant Caps", "KingsmerchantCaps.ttf", 0.80, 14, True, 8)

f = subset(TTFont(SRC / "Laila-Medium.ttf"), LATIN)
rename(f, "Kingsmerchant Text")
tighten(f, 1000, -340)
f.save(OUT / "KingsmerchantText.ttf")
print("text", (OUT / "KingsmerchantText.ttf").stat().st_size)

v = TTFont(SRC / "Cinzel.ttf")
inst = instantiateVariableFont(v, {"wght": 640})
inst.save(SRC / "Cinzel-640.ttf")
derive("Cinzel-640.ttf", "Cinzel-640.ttf", "Kingsmerchant Plate", "KingsmerchantPlate.ttf", 0.80, 20, False, 14)
