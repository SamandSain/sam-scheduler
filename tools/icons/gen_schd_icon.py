"""Write packaging/windows/schd.ico, the icon of a .schd file: a page with a folded corner and Sam Scheduler's mark on it.

  python -I tools/icons/gen_schd_icon.py

The mark is taken from packaging/windows/sam-scheduler.ico (the approved one). Needs Pillow (PIL).
"""
import io
import os
import struct
from PIL import Image, ImageDraw

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
WIN = os.path.join(REPO, "packaging", "windows")
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
INK, PAPER, FOLD = (74, 97, 112, 255), (255, 255, 255, 255), (214, 225, 232, 255)


def page(size, mark):
    """Drawn four times as large and reduced, so the edges are smooth at every size."""
    k = 4
    s = size * k
    im = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    line = max(k, round(s * 0.022))
    left, right, top, bottom = round(s * .13), round(s * .87), round(s * .03), round(s * .97)
    fold = round(s * .22)
    shape = [(left, top), (right - fold, top), (right, top + fold), (right, bottom), (left, bottom)]
    d.polygon(shape, fill=PAPER)
    d.line(shape + [shape[0], shape[1]], fill=INK, width=line, joint="curve")
    d.polygon([(right - fold, top), (right - fold, top + fold), (right, top + fold)], fill=FOLD)
    d.line([(right - fold, top), (right - fold, top + fold), (right, top + fold)], fill=INK, width=line, joint="curve")
    # The mark fills more of a small page, where it would be a smudge.
    side = round(s * (.56 if size > 24 else .66))
    m = mark.resize((side, side), Image.LANCZOS)
    im.alpha_composite(m, ((s - side) // 2, round(s * (.33 if size > 24 else .28))))
    return im.resize((size, size), Image.LANCZOS)


def main():
    ico = Image.open(os.path.join(WIN, "sam-scheduler.ico"))
    ico.size = max(ico.info["sizes"])
    mark = ico.convert("RGBA")
    blobs = []
    for size in SIZES:
        out = io.BytesIO()
        page(size, mark).save(out, "PNG", optimize=True)
        blobs.append(out.getvalue())
    head, at = struct.pack("<HHH", 0, 1, len(SIZES)), 6 + 16 * len(SIZES)
    for size, blob in zip(SIZES, blobs):
        head += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(blob), at)
        at += len(blob)
    with open(os.path.join(WIN, "schd.ico"), "wb") as f:
        f.write(head + b"".join(blobs))
    print("schd.ico", at, "bytes")


main()
