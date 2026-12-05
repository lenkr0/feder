"""Builds crates/feder-tray/assets/FederDigits-Bold.ttf: the digits 0-9 and
'?' of Inter Bold for the tray icons, with the tabular figures frozen into
the cmap (GDI cannot switch OpenType features) and the family renamed to
"Feder Digits" so an installed Inter never gets in the way.

Usage: python scripts/make-digits.py <folder with Inter-Bold.ttf from the
Inter 4.1 release> crates/feder-tray/assets   (needs fontTools)
"""
import sys
from fontTools.ttLib import TTFont
from fontTools import subset

src_dir, out_dir = sys.argv[1], sys.argv[2]
CHARS = "0123456789?"

for style in ("Bold",):
    font = TTFont(f"{src_dir}/Inter-{style}.ttf")
    cmap = font.getBestCmap()
    # Tabular figures: follow the 'tnum' single substitutions.
    tnum = {}
    gsub = font["GSUB"].table
    for rec in gsub.FeatureList.FeatureRecord:
        if rec.FeatureTag != "tnum":
            continue
        for index in rec.Feature.LookupListIndex:
            lookup = gsub.LookupList.Lookup[index]
            for st in lookup.SubTable:
                if lookup.LookupType == 7:
                    st = st.ExtSubTable
                if hasattr(st, "mapping"):
                    tnum.update(st.mapping)
    for table in font["cmap"].tables:
        if not table.isUnicode():
            continue
        for ch in "0123456789":
            name = table.cmap.get(ord(ch))
            if name in tnum:
                table.cmap[ord(ch)] = tnum[name]
    options = subset.Options()
    options.layout_features = []
    options.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14]
    options.hinting = True
    options.notdef_outline = True
    sub = subset.Subsetter(options)
    sub.populate(unicodes=[ord(c) for c in CHARS])
    sub.subset(font)
    family = "Feder Digits"
    for rec in font["name"].names:
        if rec.nameID == 1:
            rec.string = family
        elif rec.nameID == 2:
            rec.string = "Regular"
        elif rec.nameID == 4:
            rec.string = f"{family} {style}"
        elif rec.nameID == 6:
            rec.string = f"FederDigits-{style}"
        elif rec.nameID in (16, 17):
            rec.string = family if rec.nameID == 16 else "Regular"
    font["name"].names = [r for r in font["name"].names if r.nameID not in (16, 17)]
    font["OS/2"].usWeightClass = 400
    font["OS/2"].fsSelection = (font["OS/2"].fsSelection & ~0b1100001) | 0b1000000
    font["head"].macStyle = 0
    out = f"{out_dir}/FederDigits-{style}.ttf"
    font.save(out)
    check = TTFont(out)
    widths = {ch: check["hmtx"][check.getBestCmap()[ord(ch)]][0] for ch in "0123456789"}
    print(out, len(open(out, "rb").read()), "bytes, digit widths", sorted(set(widths.values())))
