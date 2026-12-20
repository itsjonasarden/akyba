# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow"]
# ///
"""The pixels that differ between two folders of pictures of the same names (pixel-check.sh diff).

Prints one line per picture that differs or is missing on one side, with the box the changes fall
in, and exits 1 if any do: a move in the design code must draw every pixel as before.
"""

import sys
from pathlib import Path

from PIL import Image, ImageChops

before, after = (Path(folder) for folder in sys.argv[1:3])
names = sorted({path.name for path in before.glob("*.png")} | {path.name for path in after.glob("*.png")})
failed = False
for name in names:
    if not (before / name).exists() or not (after / name).exists():
        print(f"{name}: only in {'after' if (after / name).exists() else 'before'}")
        failed = True
        continue
    a = Image.open(before / name).convert("RGBA")
    b = Image.open(after / name).convert("RGBA")
    if a.size != b.size:
        print(f"{name}: {a.size} before, {b.size} after")
        failed = True
        continue
    difference = ImageChops.difference(a, b)
    box = difference.getbbox()
    if box is None:
        continue
    changed = sum(1 for pixel in difference.getdata() if any(pixel))
    print(f"{name}: {changed} pixels differ, within {box}")
    failed = True
print(f"{len(names)} pictures compared: {'some differ' if failed else 'all identical'}")
sys.exit(1 if failed else 0)
