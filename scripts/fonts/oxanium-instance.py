# /// script
# dependencies = ["fonttools==4.*"]
# ///
"""Oxanium at a weight between its static files: an instance of the official variable font
(release 2.000). GPUI draws a variable font only at its default weight, so an in-between weight
needs a file of its own.

Run from the repo's root, with the release's variable file, the weight and the style's name:

    uv run scripts/fonts/oxanium-instance.py "path/to/oxanium-2.000/fonts/variable/Oxanium[wght].ttf" 350 "Text 350"
    uv run scripts/fonts/oxanium-instance.py "path/to/oxanium-2.000/fonts/variable/Oxanium[wght].ttf" 450 "Button 450"

It writes crates/akyba/assets/fonts/Oxanium-<style without spaces>.ttf. Its names don't claim to
be one of Oxanium's own styles: the family is Oxanium (so a request for Oxanium at that weight finds
it), the style is the name given, the PostScript name Oxanium-<style without spaces>. The OFL allows
a modified version, and Oxanium has no Reserved Font Name.
"""

import sys

from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

source, weight, style = sys.argv[1], int(sys.argv[2]), sys.argv[3]
postscript = "Oxanium-" + style.replace(" ", "")
out = f"crates/akyba/assets/fonts/{postscript}.ttf"

font = instancer.instantiateVariableFont(TTFont(source), {"wght": weight})
if "STAT" in font:
    del font["STAT"]
font["OS/2"].usWeightClass = weight
names = font["name"]
for record in list(names.names):
    if record.nameID in (1, 2, 3, 4, 6, 16, 17) or record.nameID >= 256:
        names.removeNames(nameID=record.nameID)
version = font["head"].fontRevision
for name_id, value in {
    1: f"Oxanium {style}",
    2: "Regular",
    3: f"{version:.3f};{postscript};instance wght={weight}",
    4: f"Oxanium {style}",
    6: postscript,
    16: "Oxanium",
    17: style,
}.items():
    names.setName(value, name_id, 3, 1, 0x409)
    names.setName(value, name_id, 1, 0, 0)
font.save(out)
print(f"Wrote {out}")
