"""SAM Scheduler installer artwork in the approved look.

    python -I tools/installer/installer_art.py            (writes packaging/wix/art)

Writes the WiX dialog bitmaps at their real sizes and the dialog icons:
  SamDialog.bmp  493 x 312  the Welcome and Completed pages (370 x 234 dialog units); text sits on the white right side
  SamBanner.bmp  493 x 58   the top band of every inner page (370 x 44 dialog units); text sits on the white left side
  SamInfo.ico, SamExclam.ico (32 px) for the small prompts, SamUp.ico and SamNew.ico (16 px) for Change destination folder

The tokens are apps/desktop/src/theme.rs's (Sam blue, deep blue, copper, panel). The mark is the approved app icon
(design-20261121, icons/app/sam-scheduler.svg), drawn here from the same 24-unit geometry. Change the look here; the
mock-ups (render_mockups.py) read these files.
"""
from __future__ import annotations

import os
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

REPO = Path(__file__).resolve().parents[2]
OUT = REPO / "packaging" / "wix" / "art"

# apps/desktop/src/theme.rs
BLUE = (30, 99, 130)
BLUE_DEEP = (21, 74, 98)
BLUE_TINT = (228, 240, 247)
BLUE_LIGHT = (159, 208, 240)  # the mark's link lines
COPPER = (199, 118, 50)
COPPER_MARK = (240, 160, 87)  # the mark's copper bar
PANEL = (238, 244, 248)
BORDER = (201, 214, 223)
INK = (34, 55, 70)
SECONDARY = (90, 109, 123)
WHITE = (255, 255, 255)

FONTS = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Fonts"


def font(size: int, weight: str = "regular") -> ImageFont.FreeTypeFont:
    names = {"regular": ["segoeui.ttf"], "semibold": ["seguisb.ttf", "segoeuib.ttf"], "bold": ["segoeuib.ttf"]}[weight]
    for name in names:
        path = FONTS / name
        if path.exists():
            return ImageFont.truetype(str(path), size)
    return ImageFont.load_default()


def draw_mark(img: Image.Image, x: float, y: float, size: float, tile: bool = True, tile_color=BLUE) -> None:
    """The approved mark (24-unit grid), supersampled 4x and pasted at (x, y) with side `size`."""
    ss = 4
    px = int(round(size * ss))
    layer = Image.new("RGBA", (px, px), (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    k = px / 24.0

    def r(x0, y0, w, h, rad, fill):
        d.rounded_rectangle([x0 * k, y0 * k, (x0 + w) * k, (y0 + h) * k], radius=rad * k, fill=fill)

    def line(points, width, fill):
        pts = [(a * k, b * k) for a, b in points]
        d.line(pts, fill=fill, width=max(1, int(width * k)), joint="curve")
        for a, b in (pts[0], pts[-1]):
            rr = width * k / 2
            d.ellipse([a - rr, b - rr, a + rr, b + rr], fill=fill)

    if tile:
        r(1, 1, 22, 22, 5, tile_color)
    line([(8.6, 6.4), (5.9, 6.4), (5.9, 10.4)], 1.4, BLUE_LIGHT)
    line([(15.4, 12.0), (18.1, 12.0), (18.1, 16.0)], 1.4, BLUE_LIGHT)
    r(8.3, 4.6, 11.5, 3.6, 1.8, WHITE)
    r(4.2, 10.2, 11.5, 3.6, 1.8, WHITE)
    r(8.3, 15.8, 11.5, 3.6, 1.8, COPPER_MARK)
    d.polygon([(5.3 * k, 15.5 * k), (7.4 * k, 17.6 * k), (5.3 * k, 19.7 * k), (3.2 * k, 17.6 * k)], fill=WHITE)
    layer = layer.resize((int(round(size)), int(round(size))), Image.LANCZOS)
    img.paste(layer, (int(round(x)), int(round(y))), layer)


def vertical_gradient(w: int, h: int, top, bottom) -> Image.Image:
    g = Image.new("RGB", (w, h))
    d = ImageDraw.Draw(g)
    for yy in range(h):
        t = yy / max(1, h - 1)
        d.line([(0, yy), (w, yy)], fill=tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3)))
    return g


# The left art panel of the big pages ends before the text column (WiX's text starts at 135 dialog units = 180 px).
PANEL_W = 164


def dialog_bitmap() -> Image.Image:
    img = Image.new("RGB", (493, 312), WHITE)
    img.paste(vertical_gradient(PANEL_W, 312, BLUE, BLUE_DEEP), (0, 0))
    over = Image.new("RGBA", (PANEL_W, 312), (0, 0, 0, 0))
    d = ImageDraw.Draw(over)
    # A quiet schedule behind the mark: bars and links, lighter blue, as in the mark.
    bars = [(18, 178, 70), (58, 196, 66), (34, 214, 84), (82, 232, 56)]
    for bx, by, bw in bars:
        d.rounded_rectangle([bx, by, bx + bw, by + 9], radius=4, fill=(255, 255, 255, 34))
    d.line([(88, 182), (100, 182), (100, 196)], fill=(159, 208, 240, 60), width=2)
    d.line([(124, 200), (130, 200), (130, 214)], fill=(159, 208, 240, 60), width=2)
    img.paste(over, (0, 0), over)
    # The mark on a white tile edge so it reads on the blue panel.
    tile = Image.new("RGBA", (76, 76), (0, 0, 0, 0))
    ImageDraw.Draw(tile).rounded_rectangle([0, 0, 75, 75], radius=17, fill=(255, 255, 255, 46))
    img.paste(tile, (22, 26), tile)
    draw_mark(img, 26, 30, 68)
    d = ImageDraw.Draw(img)
    d.text((24, 112), "SAM", font=font(26, "semibold"), fill=WHITE)
    d.text((24, 140), "Scheduler", font=font(15, "semibold"), fill=(222, 238, 248))
    d.rectangle([24, 266, 60, 268], fill=COPPER)
    d.text((24, 276), "Sam&Sain", font=font(12, "semibold"), fill=WHITE)
    # A hairline between the panel and the white page.
    d.line([(PANEL_W, 0), (PANEL_W, 312)], fill=BORDER, width=1)
    return img


def banner_bitmap() -> Image.Image:
    img = Image.new("RGB", (493, 58), WHITE)
    d = ImageDraw.Draw(img)
    # The right end carries Sam blue and the mark; titles sit on the white left part.
    x0 = 404
    d.polygon([(x0, 0), (493, 0), (493, 58), (x0 - 20, 58)], fill=BLUE)
    d.polygon([(x0 - 6, 0), (x0, 0), (x0 - 20, 58), (x0 - 26, 58)], fill=COPPER)
    draw_mark(img, 437, 8, 42, tile=False)
    return img


def icon(kind: str, size: int) -> Image.Image:
    ss = 4
    s = size * ss
    im = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    if kind in ("info", "exclam"):
        fill = BLUE if kind == "info" else COPPER
        d.ellipse([s * 0.06, s * 0.06, s * 0.94, s * 0.94], fill=fill)
        if kind == "info":
            d.ellipse([s * 0.44, s * 0.22, s * 0.56, s * 0.34], fill=WHITE)
            d.rounded_rectangle([s * 0.445, s * 0.40, s * 0.555, s * 0.76], radius=s * 0.04, fill=WHITE)
        else:
            d.rounded_rectangle([s * 0.445, s * 0.22, s * 0.555, s * 0.58], radius=s * 0.04, fill=WHITE)
            d.ellipse([s * 0.44, s * 0.66, s * 0.56, s * 0.78], fill=WHITE)
    elif kind == "up":
        d.rounded_rectangle([s * 0.08, s * 0.30, s * 0.92, s * 0.88], radius=s * 0.08, fill=BLUE_TINT, outline=BLUE, width=ss * 1)
        d.polygon([(s * 0.50, s * 0.12), (s * 0.78, s * 0.42), (s * 0.60, s * 0.42), (s * 0.60, s * 0.72),
                   (s * 0.40, s * 0.72), (s * 0.40, s * 0.42), (s * 0.22, s * 0.42)], fill=BLUE_DEEP)
    elif kind == "new":
        d.rounded_rectangle([s * 0.06, s * 0.30, s * 0.80, s * 0.88], radius=s * 0.08, fill=BLUE_TINT, outline=BLUE, width=ss * 1)
        d.rectangle([s * 0.06, s * 0.22, s * 0.40, s * 0.32], fill=BLUE)
        cx, cy = s * 0.76, s * 0.28
        d.ellipse([cx - s * 0.22, cy - s * 0.22, cx + s * 0.22, cy + s * 0.22], fill=COPPER)
        d.rectangle([cx - s * 0.13, cy - s * 0.035, cx + s * 0.13, cy + s * 0.035], fill=WHITE)
        d.rectangle([cx - s * 0.035, cy - s * 0.13, cx + s * 0.035, cy + s * 0.13], fill=WHITE)
    return im.resize((size, size), Image.LANCZOS)


def write_all(out: Path = OUT) -> list[Path]:
    out.mkdir(parents=True, exist_ok=True)
    written = []
    for name, im in (("SamDialog.bmp", dialog_bitmap()), ("SamBanner.bmp", banner_bitmap())):
        path = out / name
        im.save(path, format="BMP")
        written.append(path)
    for name, kind, sizes in (("SamInfo.ico", "info", [32, 16]), ("SamExclam.ico", "exclam", [32, 16]),
                              ("SamUp.ico", "up", [16, 32]), ("SamNew.ico", "new", [16, 32])):
        path = out / name
        big = icon(kind, max(sizes))
        big.save(path, format="ICO", sizes=[(n, n) for n in sizes], append_images=[icon(kind, n) for n in sizes])
        written.append(path)
    return written


if __name__ == "__main__":
    for p in write_all(Path(sys.argv[1]) if len(sys.argv) > 1 else OUT):
        print(p)
