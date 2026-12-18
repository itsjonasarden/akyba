# /// script
# dependencies = ["fonttools==4.*"]
# ///
"""Oxanium at weight 450, for buttons: an instance of the official variable font (release 2.000).

Run from the repo's root, with the release's variable file:

    uv run scripts/fonts/oxanium-450.py "path/to/oxanium-2.000/fonts/variable/Oxanium[wght].ttf"

It writes crates/akyba/assets/fonts/Oxanium-Button450.ttf. Its names don't claim to be one of
Oxanium's own styles: the family is Oxanium (so a request for Oxanium at 450 finds it), the style
"Button 450", the PostScript name Oxanium-Button450. The OFL allows a modified version, and Oxanium
has no Reserved Font Name.
"""

import sys

from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

OUT = "crates/akyba/assets/fonts/Oxanium-Button450.ttf"

font = instancer.instantiateVariableFont(TTFont(sys.argv[1]), {"wght": 450})
if "STAT" in font:
    del font["STAT"]
font["OS/2"].usWeightClass = 450
names = font["name"]
for record in list(names.names):
    if record.nameID in (1, 2, 3, 4, 6, 16, 17) or record.nameID >= 256:
        names.removeNames(nameID=record.nameID)
version = font["head"].fontRevision
for name_id, value in {
    1: "Oxanium Button 450",
    2: "Regular",
    3: f"{version:.3f};Oxanium-Button450;instance wght=450",
    4: "Oxanium Button 450",
    6: "Oxanium-Button450",
    16: "Oxanium",
    17: "Button 450",
}.items():
    names.setName(value, name_id, 3, 1, 0x409)
    names.setName(value, name_id, 1, 0, 0)
font.save(OUT)
print(f"Wrote {OUT}")
