"""SAM Scheduler icon set: one source for every icon.

Each icon is a list of shapes on a 24-unit grid using colour tokens, never hex values:
  rect / circle / ellipse / poly (filled shapes are convex, so egui's painter can fill them)
  line (open polyline: stroke only, round caps and joins, optional dash)
The same data writes the SVG masters (light and dark) now, and egui painter data in Phase 2.
Original artwork: drawn here from primitives; nothing is traced from the standard behaviour.

  python -I icons.py <inventory.json> <out dir>
"""
import json, math, os, sys

# ---------------------------------------------------------------- palette
FAMILIES = ["blue", "copper", "green", "teal", "violet", "gold", "red", "slate"]
PALETTE = {
    "light": {
        "blue":   {"fill": "#2f86c6", "hi": "#6db3ea", "line": "#1e6382", "tint": "#d6eaf8"},
        "copper": {"fill": "#e48a3a", "hi": "#f4b06c", "line": "#a3561d", "tint": "#fbe5d0"},
        "green":  {"fill": "#3aa26a", "hi": "#6cc895", "line": "#22744a", "tint": "#d5efdf"},
        "teal":   {"fill": "#17a2a0", "hi": "#4fc9c6", "line": "#0e7473", "tint": "#d0f0ef"},
        "violet": {"fill": "#8462d6", "hi": "#ab90ec", "line": "#5b3ea8", "tint": "#e8e0fb"},
        "gold":   {"fill": "#f2b632", "hi": "#f8d16e", "line": "#a87908", "tint": "#fdf1cf"},
        "red":    {"fill": "#e04b3c", "hi": "#f07b6f", "line": "#a52c22", "tint": "#fbdcd8"},
        "slate":  {"fill": "#8797a6", "hi": "#b3c0cb", "line": "#4b5e6e", "tint": "#e5eaef"},
        "paper": "#ffffff", "ink": "#34495a", "line": "#34495a", "white": "#ffffff", "halo": "#ffffff",
    },
    "dark": {
        "blue":   {"fill": "#3d95d6", "hi": "#7cc0f2", "line": "#1f5f8c", "tint": "#23415a"},
        "copper": {"fill": "#ec9548", "hi": "#f7bb7d", "line": "#96501c", "tint": "#4a3321"},
        "green":  {"fill": "#44b276", "hi": "#79d3a1", "line": "#23704a", "tint": "#1f3f2e"},
        "teal":   {"fill": "#22b3b0", "hi": "#5fd5d2", "line": "#0f6f6d", "tint": "#173f40"},
        "violet": {"fill": "#9275e0", "hi": "#b7a0f2", "line": "#5a3fa0", "tint": "#352b55"},
        "gold":   {"fill": "#f4bf45", "hi": "#f9d781", "line": "#9a6f0a", "tint": "#4a3d16"},
        "red":    {"fill": "#e85a4b", "hi": "#f48a7f", "line": "#9c2c23", "tint": "#4f2522"},
        "slate":  {"fill": "#95a5b3", "hi": "#bcc8d2", "line": "#4e6070", "tint": "#2e3a44"},
        "paper": "#e3eaef", "ink": "#34495a", "line": "#d3dde5", "white": "#ffffff", "halo": "#1f2930",
    },
    # Disabled buttons: one grey family for every colour, never faded colour.
    "disabled": {f: {"fill": "#c3ccd3", "hi": "#d6dde2", "line": "#9aa7b1", "tint": "#eef1f3"} for f in FAMILIES} | {
        "paper": "#f6f8f9", "ink": "#9aa7b1", "line": "#9aa7b1", "white": "#ffffff", "halo": "#ffffff"},
    "disabled-dark": {f: {"fill": "#4f5d68", "hi": "#5d6b76", "line": "#6f7e8a", "tint": "#333f48"} for f in FAMILIES} | {
        "paper": "#3a4650", "ink": "#6f7e8a", "line": "#6f7e8a", "white": "#8a98a3", "halo": "#1f2930"},
}

# Depth treatment: every main face sits on a
# darker under-edge of its family (`deep`, offset DEPTH units down) and is lit from above: a gradient from `top` to `fill`
# (token "fam.grad"), no outline. Values are those of design/logo-20261122/claude/make.py treatment C.
DEPTH = 1.25
_TOP = {"blue": "#7cc0f2", "copper": "#f6bc7f", "green": "#79d3a1", "teal": "#5fd5d2", "violet": "#b7a0f2", "gold": "#f9d781", "red": "#f48a7f", "slate": "#bcc8d2"}
_DEEP = {"blue": "#174f6e", "copper": "#8a4615", "green": "#1b5c3a", "teal": "#0b5c5b", "violet": "#48318a", "gold": "#8a6306", "red": "#86231b", "slate": "#3d4d5a"}

def _shade(hex_, k):
    return "#%02x%02x%02x" % tuple(int(int(hex_[i:i + 2], 16) * k) for i in (1, 3, 5))

for _theme, _p in PALETTE.items():
    for _f in FAMILIES:
        if _theme == "light":
            _p[_f]["top"], _p[_f]["deep"] = _TOP[_f], _DEEP[_f]
        elif _theme == "dark":
            _p[_f]["top"], _p[_f]["deep"] = _p[_f]["hi"], _shade(_p[_f]["fill"], 0.5)
        else:  # disabled: one grey family, flat
            _p[_f]["top"], _p[_f]["deep"] = _p[_f]["fill"], _shade(_p[_f]["fill"], 0.86)
    _p["paperdeep"] = {"light": "#c9d6df", "dark": "#aab9c4", "disabled": "#dde3e8", "disabled-dark": "#2d3841"}[_theme]

def color(theme, token):
    if token in (None, "none"):
        return "none"
    if token.startswith("vg:"):
        return "url(#%s)" % token[3:].replace("#", "").replace(":", "-")
    if token.startswith("#"):
        return token
    if "." in token:
        fam, role = token.split(".")
        if role == "grad":
            return PALETTE[theme][fam]["fill"] if theme.startswith("disabled") else f"url(#g-{fam})"
        return PALETTE[theme][fam][role]
    return PALETTE[theme][token]

# ---------------------------------------------------------------- primitives
SW = 1.5

def rect(x, y, w, h, fill, stroke=None, r=1.5, sw=SW):
    return {"t": "rect", "x": x, "y": y, "w": w, "h": h, "r": r, "fill": fill, "stroke": stroke, "sw": sw}

def circle(cx, cy, r, fill, stroke=None, sw=SW):
    return {"t": "circle", "cx": cx, "cy": cy, "r": r, "fill": fill, "stroke": stroke, "sw": sw}

def ellipse(cx, cy, rx, ry, fill, stroke=None, sw=SW):
    return {"t": "ellipse", "cx": cx, "cy": cy, "rx": rx, "ry": ry, "fill": fill, "stroke": stroke, "sw": sw}

def convex(pts):
    sign = 0
    n = len(pts)
    for i in range(n):
        a, b, c = pts[i], pts[(i + 1) % n], pts[(i + 2) % n]
        z = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
        if abs(z) < 1e-9:
            continue
        s = 1 if z > 0 else -1
        if sign and s != sign:
            return False
        sign = s
    return True

def poly(pts, fill, stroke=None, sw=SW):
    pts = [[round(x, 3), round(y, 3)] for x, y in pts]
    if fill not in (None, "none"):
        assert convex(pts), f"filled polygon must be convex: {pts}"
    return {"t": "poly", "pts": pts, "fill": fill, "stroke": stroke, "sw": sw}

def line(pts, stroke, sw=SW, dash=None):
    return {"t": "line", "pts": [[round(x, 3), round(y, 3)] for x, y in pts], "stroke": stroke, "sw": sw, "dash": dash}

def arc_pts(cx, cy, r, a0, a1, steps=None):
    """Points on a circle, angles in degrees, screen coordinates (0 = east, 90 = south)."""
    steps = steps or max(6, int(abs(a1 - a0) / 12))
    return [(cx + r * math.cos(math.radians(a0 + (a1 - a0) * i / steps)), cy + r * math.sin(math.radians(a0 + (a1 - a0) * i / steps))) for i in range(steps + 1)]

def arc(cx, cy, r, a0, a1, stroke, sw=SW, dash=None):
    return line(arc_pts(cx, cy, r, a0, a1), stroke, sw, dash)

def head(tip, deg, size, fill, stroke=None):
    """A filled arrowhead with its tip at `tip`, pointing along `deg`."""
    a = math.radians(deg)
    bx, by = tip[0] - size * math.cos(a), tip[1] - size * math.sin(a)
    px, py = -math.sin(a) * size * 0.62, math.cos(a) * size * 0.62
    return poly([tip, (bx + px, by + py), (bx - px, by - py)], fill, stroke, 1.0 if stroke else SW)

def arc_arrow(cx, cy, r, a0, a1, stroke, sw=2.6, size=4.6, lead=None, tail=None):
    """An arc with an arrowhead at its a1 end, the head along the arc's tangent. Optional straight lead-in/out points."""
    pts = arc_pts(cx, cy, r, a0, a1)
    d = 1 if a1 > a0 else -1
    tang = a1 + 90 * d
    end = pts[-1]
    pts = ([lead] if lead else []) + pts
    tip = (end[0] + size * 0.55 * math.cos(math.radians(tang)), end[1] + size * 0.55 * math.sin(math.radians(tang)))
    return [line(pts, stroke, sw), head(tip, tang, size, stroke)]

def rot(pts, deg, c):
    a = math.radians(deg)
    return [(c[0] + (x - c[0]) * math.cos(a) - (y - c[1]) * math.sin(a), c[1] + (x - c[0]) * math.sin(a) + (y - c[1]) * math.cos(a)) for x, y in pts]

def F(f):
    return {k: f"{f}.{k}" for k in ("fill", "hi", "line", "tint")}

# ---------------------------------------------------------------- shared objects
def sheet(x=4, y=2, w=14, h=20, fold=4.5, fill="paper", stroke="ink"):
    s = [poly([(x, y), (x + w - fold, y), (x + w, y + fold), (x + w, y + h), (x, y + h)], fill, stroke),
         poly([(x + w - fold, y), (x + w - fold, y + fold), (x + w, y + fold)], "slate.tint", stroke, 1.2)]
    return s

def sheet_lines(x, y, w, n, gap=3.2, color="slate.hi", sw=1.6):
    return [line([(x, y + i * gap), (x + w - (i % 2) * 2.5, y + i * gap)], color, sw) for i in range(n)]

def gantt_bars(x=3, y=4, scale=1.0, colors=("blue", "green", "red"), links=True):
    c = colors
    s = []
    bars = [(x, y, 9), (x + 5, y + 6, 10), (x + 9, y + 12, 9)]
    if links:
        s.append(line([(x + 9 + 0.5, y + 1.75), (x + 10.5, y + 1.75), (x + 10.5, y + 4.6)], "line", 1.2))
        s.append(line([(x + 15 + 0.5, y + 7.75), (x + 16.5, y + 7.75), (x + 16.5, y + 10.6)], "line", 1.2))
    for (bx, by, bw), f in zip(bars, c):
        s.append(rect(bx, by, bw, 3.5, F(f)["fill"], F(f)["line"], 1.2, 1.1))
    return s

def folder(f, open_=False, x=2.5, y=4.5, w=19, h=15):
    k = F(f)
    s = [poly([(x, y + 1.2), (x + 1.2, y), (x + 6.5, y), (x + 8.5, y + 2.2), (x + 8.5, y + 4), (x, y + 4)], k["fill"], k["line"]),
         rect(x, y + 2.2, w, h - 2.2, k["fill"], k["line"], 1.6)]
    if open_:
        s.append(poly([(x + 3.2, y + 6.5), (x + w + 1.2, y + 6.5), (x + w - 1.6, y + h), (x, y + h)], k["hi"], k["line"]))
    else:
        s.append(rect(x, y + 5, w, h - 5, k["hi"], k["line"], 1.6))
    return s

def person(cx=12, cy=7.5, scale=1.0, f="teal", stroke=True):
    k = F(f)
    r = 3.6 * scale
    body_w, body_h = 12 * scale, 7.5 * scale
    return [rect(cx - body_w / 2, cy + r + 1.2 * scale, body_w, body_h, k["fill"], k["line"] if stroke else None, body_h * 0.62),
            circle(cx, cy, r, k["hi"], k["line"] if stroke else None)]

def tag(f="violet", cx=11.5, cy=12, deg=-45, size=1.0):
    k = F(f)
    pts = [(-10.5, 0), (-5.8, -4.7), (9.8, -4.7), (9.8, 4.7), (-5.8, 4.7)]
    pts = [(cx + x * size, cy + y * size) for x, y in pts]
    pts = rot(pts, deg, (cx, cy))
    hole = rot([(cx - 5.2 * size, cy)], deg, (cx, cy))[0]
    stripe = rot([(cx - 1.5 * size, cy - 1.6 * size), (cx + 6.5 * size, cy - 1.6 * size)], deg, (cx, cy))
    stripe2 = rot([(cx - 1.5 * size, cy + 1.6 * size), (cx + 4.5 * size, cy + 1.6 * size)], deg, (cx, cy))
    return [poly(pts, k["fill"], k["line"]), circle(hole[0], hole[1], 1.5 * size, "white", k["line"], 1.1),
            line(stripe, k["hi"], 1.4 * max(size, 0.7)), line(stripe2, k["hi"], 1.4 * max(size, 0.7))]

def calendar(top="red", x=3, y=4, w=18, h=17, mark="blue"):
    k = F(top)
    s = [rect(x, y, w, h, "paper", "ink", 2), rect(x, y, w, 5, k["fill"], k["line"], 2),
         rect(x + 4, y - 2, 2.2, 4.4, "slate.line", None, 1.1), rect(x + w - 6.2, y - 2, 2.2, 4.4, "slate.line", None, 1.1)]
    for row in range(2):
        for col in range(4):
            cx, cy = x + 2.6 + col * 3.9, y + 8 + row * 4.4
            fill = F(mark)["fill"] if (row, col) == (1, 1) else "slate.hi"
            s.append(rect(cx, cy, 2.6, 2.6, fill, None, 0.6))
    return s

def coin(cx=12, cy=12, r=7, f="gold"):
    k = F(f)
    return [circle(cx, cy, r, k["fill"], k["line"]), circle(cx, cy, r * 0.62, k["hi"], None),
            line([(cx, cy - r * 0.38), (cx, cy + r * 0.38)], k["line"], 1.6)]

def coins_stack(x=4, y=6, f="gold"):
    k = F(f)
    s = []
    for i, yy in enumerate((17, 13, 9)):
        s.append(rect(x, y + yy - 9 - 0.5, 14, 4.5, k["fill"], k["line"], 2.2))
        s.append(ellipse(x + 7, y + yy - 9, 7, 2.3, k["hi"], k["line"], 1.2))
    return s

def ellipse_arc(cx, cy, rx, ry, a0, a1, stroke, sw=SW):
    """Part of an ellipse's outline, angles in degrees as in arc_pts (0 = east, 90 = south)."""
    return line([(px, cy + (py - cy) * ry / rx) for px, py in arc_pts(cx, cy, rx, a0, a1)], stroke, sw)

def cylinder(f="blue", x=4.5, y=4, w=15, h=16):
    # The bottom outline and the bands follow the caps' ellipse (ry), so the outline meets the filled bottom
    # and stays on the 24-unit grid (a circular arc of radius rx hung below the body to y + h + rx).
    k = F(f)
    cx, rx, ry = x + w / 2, w / 2, 2.6
    return [rect(x, y, w, h, k["fill"], None, 0.01),
            ellipse(cx, y + h, rx, ry, k["fill"], None),
            line([(x, y), (x, y + h)], k["line"]), line([(x + w, y), (x + w, y + h)], k["line"]),
            ellipse_arc(cx, y + h, rx, ry, 0, 180, k["line"]),
            ellipse_arc(cx, y + h * 0.36, rx, ry, 10, 170, "white", 1.2), ellipse_arc(cx, y + h * 0.68, rx, ry, 10, 170, "white", 1.2),
            ellipse(cx, y, rx, ry, k["hi"], k["line"])]

def window(x=2.5, y=3.5, w=19, h=17, band="blue"):
    return [rect(x, y, w, h, "paper", "ink", 2), rect(x, y, w, 4, F(band)["fill"], F(band)["line"], 2)]

def gauge(cx=12, cy=14, r=8.5, needle=-55):
    s = [arc(cx, cy, r, 180, 240, "green.fill", 3.2), arc(cx, cy, r, 244, 296, "gold.fill", 3.2), arc(cx, cy, r, 300, 360, "red.fill", 3.2)]
    tip = (cx + (r - 2.2) * math.cos(math.radians(needle)), cy + (r - 2.2) * math.sin(math.radians(needle)))
    s += [line([(cx, cy), tip], "line", 1.8), circle(cx, cy, 2, "slate.line", None)]
    return s

def flag(f="red", x=5, y=3):
    k = F(f)
    return [line([(x, y), (x, y + 18)], "line", 1.8),
            poly([(x, y + 1), (x + 13, y + 1), (x + 10, y + 5.5), (x, y + 5.5)], k["fill"], None),
            poly([(x, y + 5.5), (x + 10, y + 5.5), (x + 13, y + 10), (x, y + 10)], k["fill"], None),
            line([(x, y + 1), (x + 13, y + 1), (x + 10, y + 5.5), (x + 13, y + 10), (x, y + 10)], k["line"])]

def triangle_warn(f="gold"):
    k = F(f)
    return [poly([(12, 2.8), (21.8, 20), (2.2, 20)], k["fill"], k["line"]),
            line([(12, 8.6), (12, 13.8)], "ink", 2.2), circle(12, 16.9, 1.2, "ink")]

def magnifier(cx=10, cy=10, r=5.8, f="blue", handle="slate"):
    return [line([(cx + r * 0.72, cy + r * 0.72), (cx + r * 1.75, cy + r * 1.75)], F(handle)["line"], 3.2),
            circle(cx, cy, r, F(f)["tint"], F(f)["fill"], 2.2)]

def envelope(x=2.5, y=5, w=19, h=14, f="blue"):
    k = F(f)
    return [rect(x, y, w, h, "paper", k["line"], 1.6), line([(x + 0.8, y + 1), (x + w / 2, y + h * 0.55), (x + w - 0.8, y + 1)], k["fill"], 1.8)]

def globe(cx=12, cy=12, r=8.5, f="blue"):
    k = F(f)
    return [circle(cx, cy, r, k["fill"], k["line"]),
            ellipse(cx, cy, r * 0.42, r - 0.3, "none", "white", 1.2),
            line([(cx - r + 0.6, cy), (cx + r - 0.6, cy)], "white", 1.2),
            arc(cx, cy - r * 1.35, r * 1.5, 60, 120, "white", 1.0), arc(cx, cy + r * 1.35, r * 1.5, 240, 300, "white", 1.0)]

def gear(cx=12, cy=12, r=6.2, f="slate", teeth=8):
    k = F(f)
    s = []
    for i in range(teeth):
        pts = rot([(cx - 1.5, cy - r - 2.2), (cx + 1.5, cy - r - 2.2), (cx + 1.9, cy - r + 1), (cx - 1.9, cy - r + 1)], i * 360 / teeth, (cx, cy))
        s.append(poly(pts, k["fill"], k["line"], 1.1))
    s += [circle(cx, cy, r, k["fill"], k["line"]), circle(cx, cy, r * 0.42, "white", k["line"], 1.1)]
    return s

def org(f="teal", nodes_person=False):
    k = F(f)
    s = [line([(12, 8), (12, 11), (5.5, 11), (5.5, 14)], "line", 1.4), line([(12, 11), (18.5, 11), (18.5, 14)], "line", 1.4)]
    if nodes_person:
        s += person(12, 4.6, 0.55, f) + person(5.5, 15.6, 0.55, f) + person(18.5, 15.6, 0.55, f)
    else:
        s += [rect(8, 2.5, 8, 5.5, k["fill"], k["line"], 1.4), rect(1.8, 14, 7.4, 5.5, k["hi"], k["line"], 1.4), rect(14.8, 14, 7.4, 5.5, k["hi"], k["line"], 1.4)]
    return s

def checklist(f="green", x=4, y=3):
    k = F(f)
    s = [rect(x, y, 16, 18, "paper", "ink", 2)]
    for i in range(3):
        yy = y + 3.5 + i * 5
        s.append(rect(x + 2.2, yy, 3.6, 3.6, k["fill"], k["line"], 0.8, 1.0))
        s.append(line([(x + 2.9, yy + 1.9), (x + 3.8, yy + 2.8), (x + 5.2, yy + 1.0)], "white", 1.1))
        s.append(line([(x + 7.5, yy + 1.8), (x + 13.5 - (i % 2) * 2, yy + 1.8)], "slate.hi", 1.6))
    return s

def clipboard(f="copper", inner=True):
    k = F(f)
    s = [rect(4, 3.5, 16, 18.5, k["fill"], k["line"], 2), rect(6.5, 6.5, 11, 13.5, "paper", None, 0.8), rect(8.5, 2, 7, 3.6, "slate.fill", "slate.line", 1.2)]
    if inner:
        s += [line([(8.5, 10.5), (15.5, 10.5)], "slate.hi", 1.6), line([(8.5, 13.8), (14, 13.8)], "slate.hi", 1.6), line([(8.5, 17), (15.5, 17)], "slate.hi", 1.6)]
    return s

def table_grid(x=3, y=4, w=18, h=16, header="blue", col=None):
    k = F(header)
    s = [rect(x, y, w, h, "paper", "ink", 1.8), rect(x, y, w, 4.2, k["fill"], k["line"], 1.8)]
    if col is not None:
        s.append(rect(x + col[0], y + 4.2, col[1], h - 4.2, F(col[2])["tint"], None, 0.01))
    s += [line([(x + 0.8, y + 8.3), (x + w - 0.8, y + 8.3)], "slate.hi", 1.1), line([(x + 0.8, y + 12.2), (x + w - 0.8, y + 12.2)], "slate.hi", 1.1),
          line([(x + 6.5, y + 4.6), (x + 6.5, y + h - 0.8)], "slate.hi", 1.1)]
    return s

def histogram(f="copper", x=3, base=20, heights=(6, 10, 14, 9, 5), w=3.0, gap=0.6):
    k = F(f)
    s = [line([(x - 0.5, base + 0.2), (x + len(heights) * (w + gap) + 0.3, base + 0.2)], "line", 1.4)]
    for i, hgt in enumerate(heights):
        s.append(rect(x + i * (w + gap), base - hgt, w, hgt, k["fill"], k["line"], 0.6, 1.0))
    return s

def curve_s(x=3, y=19, w=18, h=14, f="green"):
    pts = [(x + w * t, y - h * (1 / (1 + math.exp(-9 * (t - 0.5))))) for t in [i / 16 for i in range(17)]]
    return [line([(x, y - h - 1), (x, y + 0.5), (x + w + 0.5, y + 0.5)], "line", 1.4), line(pts, F(f)["fill"], 2.2)]

def bar(x, y, w, f, h=3.6):
    return rect(x, y, w, h, F(f)["fill"], F(f)["line"], 1.2, 1.1)

def dd_line(x=12, y0=2.5, y1=21.5):
    return [line([(x, y0 + 2), (x, y1)], "copper.fill", 1.6, dash=[2, 1.6]), poly([(x - 2.2, y0), (x + 2.2, y0), (x, y0 + 2.6)], "copper.fill", None)]

def layout_win():
    return window(2.5, 3.5, 19, 17, "blue") + [line([(9.5, 7.8), (9.5, 19.8)], "slate.hi", 1.2),
            line([(4, 10), (8.2, 10)], "slate.hi", 1.4), line([(4, 13.2), (8.2, 13.2)], "slate.hi", 1.4), line([(4, 16.4), (8.2, 16.4)], "slate.hi", 1.4),
            bar(10.8, 9, 5.5, "blue", 2.4), bar(13, 12.2, 6.5, "green", 2.4), bar(15.2, 15.4, 4.5, "red", 2.4)]

def wbs_rows(x=3, f=("blue", "copper", "green")):
    s = [line([(x + 2.2, 7.5), (x + 2.2, 17.3), (x + 6, 17.3)], "line", 1.3), line([(x + 2.2, 12.3), (x + 6, 12.3)], "line", 1.3)]
    s += [rect(x, 3, 12, 4.4, F(f[0])["fill"], F(f[0])["line"], 1.2), rect(x + 6, 10.2, 12, 4.2, F(f[1])["fill"], F(f[1])["line"], 1.2),
          rect(x + 6, 15.2, 12, 4.2, F(f[2])["fill"], F(f[2])["line"], 1.2)]
    return s

# ---------------------------------------------------------------- badges (lower right)
BX, BY, BR = 18.2, 18.2, 5.2

def badge(kind, f):
    k = F(f)
    s = [circle(BX, BY, BR, k["fill"], "halo", 1.6)]
    w = "white"
    x, y = BX, BY
    if kind == "plus":
        s += [line([(x - 2.6, y), (x + 2.6, y)], w, 1.7), line([(x, y - 2.6), (x, y + 2.6)], w, 1.7)]
    elif kind == "minus":
        s += [line([(x - 2.6, y), (x + 2.6, y)], w, 1.8)]
    elif kind == "x":
        s += [line([(x - 2, y - 2), (x + 2, y + 2)], w, 1.7), line([(x + 2, y - 2), (x - 2, y + 2)], w, 1.7)]
    elif kind == "check":
        s += [line([(x - 2.5, y + 0.1), (x - 0.7, y + 1.9), (x + 2.6, y - 1.8)], w, 1.7)]
    elif kind == "down":
        s += [line([(x, y - 2.8), (x, y + 2.2)], w, 1.6), line([(x - 2.3, y), (x, y + 2.5), (x + 2.3, y)], w, 1.6)]
    elif kind == "up":
        s += [line([(x, y + 2.8), (x, y - 2.2)], w, 1.6), line([(x - 2.3, y), (x, y - 2.5), (x + 2.3, y)], w, 1.6)]
    elif kind == "right":
        s += [line([(x - 2.8, y), (x + 2.2, y)], w, 1.6), line([(x, y - 2.3), (x + 2.5, y), (x, y + 2.3)], w, 1.6)]
    elif kind == "left":
        s += [line([(x + 2.8, y), (x - 2.2, y)], w, 1.6), line([(x, y - 2.3), (x - 2.5, y), (x, y + 2.3)], w, 1.6)]
    elif kind == "gear":
        for i in range(6):
            p = rot([(x, y - 3.3), (x, y - 1.6)], i * 60, (x, y))
            s.append(line(p, w, 1.5))
        s += [circle(x, y, 1.9, "none", w, 1.4)]
    elif kind == "find":
        s += [circle(x - 0.7, y - 0.7, 1.9, "none", w, 1.4), line([(x + 0.7, y + 0.7), (x + 2.6, y + 2.6)], w, 1.6)]
    elif kind == "clock":
        s += [circle(x, y, 3.1, "none", w, 1.2), line([(x, y - 1.9), (x, y), (x + 1.5, y + 0.9)], w, 1.2)]
    elif kind == "play":
        s += [poly([(x - 1.5, y - 2.6), (x + 2.8, y), (x - 1.5, y + 2.6)], w)]
    elif kind == "pencil":
        s += [line([(x - 2.3, y + 2.3), (x + 2.1, y - 2.1)], w, 2.0), poly([(x - 2.9, y + 2.9), (x - 2.6, y + 1.3), (x - 1.3, y + 2.6)], w)]
    elif kind == "star":
        pts = [(x + 3.1 * math.cos(math.radians(-90 + i * 72)), y + 3.1 * math.sin(math.radians(-90 + i * 72))) for i in range(5)]
        inner = [(x + 1.25 * math.cos(math.radians(-54 + i * 72)), y + 1.25 * math.sin(math.radians(-54 + i * 72))) for i in range(5)]
        s += [poly(inner, w)]
        for i in range(5):
            s.append(poly([pts[i], inner[i], inner[(i - 1) % 5]], w))
    elif kind == "lock":
        s += [rect(x - 2.4, y - 0.6, 4.8, 3.6, w, None, 0.6), arc(x, y - 0.8, 1.6, 180, 360, w, 1.3), line([(x - 1.6, y - 0.8), (x - 1.6, y - 0.2)], w, 1.3), line([(x + 1.6, y - 0.8), (x + 1.6, y - 0.2)], w, 1.3)]
    elif kind == "link":
        s += [line(rot([(x - 3, y - 1), (x - 0.5, y - 1), (x - 0.5, y + 1), (x - 3, y + 1), (x - 3, y - 1)], -45, (x, y)), w, 1.2),
              line(rot([(x + 0.5, y - 1), (x + 3, y - 1), (x + 3, y + 1), (x + 0.5, y + 1), (x + 0.5, y - 1)], -45, (x, y)), w, 1.2)]
    elif kind == "refresh":
        s += [arc(x, y, 2.6, -60, 220, w, 1.4), poly([(x + 1.0, y - 3.8), (x + 3.4, y - 2.6), (x + 1.2, y - 1.0)], w)]
    elif kind == "eye":
        s += [line(arc_pts(x, y + 3.2, 4.4, 220, 320) + arc_pts(x, y - 3.2, 4.4, 40, 140), w, 1.2), circle(x, y, 1.2, w)]
    elif kind == "question":
        s += [arc(x, y - 1.2, 1.7, 180, 400, w, 1.5), line([(x + 0.0, y + 0.5), (x, y + 1.2)], w, 1.5), circle(x, y + 2.8, 0.8, w)]
    elif kind == "bang":
        s += [line([(x, y - 2.8), (x, y + 0.8)], w, 1.8), circle(x, y + 2.7, 0.9, w)]
    elif kind == "person":
        s += [circle(x, y - 1.4, 1.5, w), rect(x - 2.7, y + 0.6, 5.4, 2.8, w, None, 1.4)]
    elif kind == "folder":
        s += [rect(x - 2.9, y - 1.6, 5.8, 4.4, w, None, 0.6), rect(x - 2.9, y - 2.6, 2.6, 1.6, w, None, 0.4)]
    elif kind == "bars":
        s += [rect(x - 3, y - 2.4, 3.6, 1.9, w, None, 0.5), rect(x - 0.8, y + 0.5, 3.8, 1.9, w, None, 0.5)]
    elif kind == "globe":
        s += [circle(x, y, 3.0, "none", w, 1.1), ellipse(x, y, 1.2, 2.9, "none", w, 0.9), line([(x - 2.8, y), (x + 2.8, y)], w, 0.9)]
    elif kind == "coin":
        s += [circle(x, y, 2.6, "none", w, 1.3), line([(x, y - 1.3), (x, y + 1.3)], w, 1.2)]
    elif kind == "share":
        s += [line([(x - 2.2, y), (x + 2, y - 2), (x + 2, y + 2), (x - 2.2, y)], w, 1.0), circle(x - 2.2, y, 1.1, w), circle(x + 2, y - 2, 1.1, w), circle(x + 2, y + 2, 1.1, w)]
    elif kind == "copy":
        s += [rect(x - 2.6, y - 2.6, 3.6, 3.6, "none", w, 0.5, 1.1), rect(x - 1.0, y - 1.0, 3.6, 3.6, w, None, 0.5)]
    elif kind == "save":
        s += [rect(x - 2.7, y - 2.7, 5.4, 5.4, w, None, 0.6), rect(x - 1.4, y - 2.7, 2.8, 1.8, k["fill"], None, 0.2), rect(x - 1.6, y + 0.6, 3.2, 1.6, k["fill"], None, 0.2)]
    elif kind == "slash":
        s += [circle(x, y, 2.8, "none", w, 1.3), line([(x - 2, y + 2), (x + 2, y - 2)], w, 1.3)]
    else:
        raise ValueError(kind)
    return s

# ---------------------------------------------------------------- the glyphs
ICONS = {}

def _offset(s, dy):
    t = dict(s)
    t["stroke"] = None
    if s["t"] == "rect":
        t["y"] = s["y"] + dy
    elif s["t"] in ("circle", "ellipse"):
        t["cy"] = s["cy"] + dy
    else:
        t["pts"] = [[x, round(y + dy, 3)] for x, y in s["pts"]]
    return t

def _under(fill):
    """The under-edge colour for a face filled with `fill`."""
    if "." in fill:
        fam, role = fill.split(".")
        return f"{fam}.deep" if role == "fill" else f"{fam}.line"
    return "paperdeep"

def depth(shapes):
    """Depth treatment: every outlined face loses its outline and gains an under-edge; family-fill faces get a lit gradient."""
    out = []
    for s in shapes:
        if s["t"] != "line" and s["fill"] not in (None, "none") and s["stroke"] not in (None, "none"):
            out.append(_offset(s, DEPTH) | {"fill": _under(s["fill"])})
            face = dict(s)
            face["stroke"] = None
            if s["fill"].endswith(".fill"):
                face["fill"] = s["fill"][:-5] + ".grad"
            out.append(face)
        else:
            out.append(s)
    return out

def _extent(s):
    if s["t"] == "rect":
        return s["x"], s["y"], s["x"] + s["w"], s["y"] + s["h"]
    if s["t"] == "circle":
        return s["cx"] - s["r"], s["cy"] - s["r"], s["cx"] + s["r"], s["cy"] + s["r"]
    if s["t"] == "ellipse":
        return s["cx"] - s["rx"], s["cy"] - s["ry"], s["cx"] + s["rx"], s["cy"] + s["ry"]
    h = s["sw"] / 2 if s["t"] == "line" or s["stroke"] not in (None, "none") else 0
    xs, ys = [p[0] for p in s["pts"]], [p[1] for p in s["pts"]]
    return min(xs) - h, min(ys) - h, max(xs) + h, max(ys) + h

def _xf(s, k, tx, ty):
    t = dict(s)
    if s["t"] == "rect":
        t.update(x=s["x"] * k + tx, y=s["y"] * k + ty, w=s["w"] * k, h=s["h"] * k, r=s["r"] * k)
    elif s["t"] == "circle":
        t.update(cx=s["cx"] * k + tx, cy=s["cy"] * k + ty, r=s["r"] * k)
    elif s["t"] == "ellipse":
        t.update(cx=s["cx"] * k + tx, cy=s["cy"] * k + ty, rx=s["rx"] * k, ry=s["ry"] * k)
    else:
        t["pts"] = [[round(x * k + tx, 3), round(y * k + ty, 3)] for x, y in s["pts"]]
    t["sw"] = s["sw"] * k
    if s.get("dash"):
        t["dash"] = [d * k for d in s["dash"]]
    return t

def fit(shapes, lo=0.4, hi=23.6):
    """The under-edges push art past the bottom of the 24-unit grid: shrink a little and shift so everything stays inside."""
    ex = [_extent(s) for s in shapes]
    x0, y0, x1, y1 = min(e[0] for e in ex), min(e[1] for e in ex), max(e[2] for e in ex), max(e[3] for e in ex)
    if x0 >= lo and y0 >= lo and x1 <= hi and y1 <= hi:
        return shapes
    k = min(1.0, (hi - lo) / (x1 - x0), (hi - lo) / (y1 - y0))
    tx = ty = 0.0
    nx0, ny0, nx1, ny1 = x0 * k, y0 * k, x1 * k, y1 * k
    tx = lo - nx0 if nx0 < lo else (hi - nx1 if nx1 > hi else 0.0)
    ty = lo - ny0 if ny0 < lo else (hi - ny1 if ny1 > hi else 0.0)
    return [_xf(s, k, tx, ty) for s in shapes]

def icon(name, desc, *parts):
    shapes = []
    for p in parts:
        shapes += p if isinstance(p, list) else [p]
    assert name not in ICONS, name
    ICONS[name] = {"desc": desc, "shapes": fit(depth(shapes))}

# Navigation and views (blue)
icon("projects", "Projects window: a blue project folder holding schedule bars", folder("blue"), bar(6, 12, 6, "copper", 2.4), bar(9.5, 15.5, 8, "green", 2.4))
icon("project-open", "Open the selected project", folder("blue", open_=True))
icon("eps", "Enterprise Project Structure: a tree of nodes", org("blue"), rect(8, 2.5, 8, 5.5, "copper.fill", "copper.line", 1.4))
icon("portfolio", "Project portfolio: a fan of project cards",
     rect(2.5, 9, 13, 11, "blue.tint", "blue.line", 1.6), rect(5.5, 6, 13, 11, "blue.hi", "blue.line", 1.6), rect(8.5, 3, 13, 11, "blue.fill", "blue.line", 1.6),
     line([(11, 7), (18.5, 7)], "white", 1.5), line([(11, 10), (16, 10)], "white", 1.5))
icon("activities", "Activities window: stepped schedule bars with logic", gantt_bars())
icon("wbs", "WBS: an indented breakdown", wbs_rows())
icon("resources", "Resources: people", person(15.5, 6.8, 0.82, "teal"), person(9, 8.5, 1.0, "teal"))
icon("roles", "Roles: a person with a role tag", person(10, 7.5, 1.0, "teal"), tag("violet", 18, 17.2, -45, 0.48))
icon("obs", "OBS: an organisation of people", org("teal", nodes_person=True))
icon("assignments", "Resource Assignments: a person on a schedule bar", person(8, 6.2, 0.82, "teal"), bar(9.5, 16, 12, "green", 4))
icon("tracking", "Tracking: a dashboard pie and bars",
     poly([(9, 9)] + arc_pts(9, 9, 6.5, -90, 30), "blue.fill", "blue.line", 1.2), poly([(9, 9)] + arc_pts(9, 9, 6.5, 30, 150), "copper.fill", "copper.line", 1.2),
     poly([(9, 9)] + arc_pts(9, 9, 6.5, 150, 270), "green.fill", "green.line", 1.2),
     rect(14.5, 15, 2.6, 6, "teal.fill", "teal.line", 0.6, 1.0), rect(18.4, 11.5, 2.6, 9.5, "violet.fill", "violet.line", 0.6, 1.0))
icon("table", "Show the table", table_grid())
icon("gantt", "Gantt chart: timescale over bars",
     rect(2.5, 3, 19, 18, "paper", "ink", 1.8), rect(2.5, 3, 19, 3.6, "blue.tint", "blue.line", 1.8),
     line([(8.8, 3.6), (8.8, 6.2)], "blue.line", 1.0), line([(15.2, 3.6), (15.2, 6.2)], "blue.line", 1.0),
     bar(4.5, 9, 8, "blue", 2.8), bar(9, 13, 9, "green", 2.8), bar(12.5, 17, 7, "red", 2.8))
icon("relationship-lines", "Relationship lines between bars",
     bar(3, 4.5, 9, "blue"), bar(12, 15.5, 9, "green"),
     line([(12, 6.3), (14.5, 6.3), (14.5, 10.5), (7.5, 10.5), (7.5, 17.3), (10, 17.3)], "copper.fill", 1.6), head((12, 17.3), 0, 3, "copper.fill"))
icon("network", "Activity Network: boxes joined by logic",
     rect(2, 4, 7, 5.5, "blue.fill", "blue.line", 1.2), rect(2, 14.5, 7, 5.5, "blue.fill", "blue.line", 1.2), rect(15, 9.2, 7, 5.5, "copper.fill", "copper.line", 1.2),
     line([(9, 6.75), (12, 6.75), (12, 11.95), (13, 11.95)], "line", 1.4), line([(9, 17.25), (12, 17.25), (12, 11.95)], "line", 1.4), head((15, 11.95), 0, 2.6, "line"))
icon("visualizer", "Visualizer: swimlanes of bars",
     rect(2.5, 3, 19, 18, "paper", "ink", 1.8), rect(2.5, 3, 4.2, 18, "violet.tint", None, 0.01), line([(6.7, 3.6), (6.7, 20.4)], "ink", 1.0),
     line([(3, 9), (21, 9)], "slate.hi", 1.0), line([(3, 15), (21, 15)], "slate.hi", 1.0),
     bar(8, 4.8, 6, "violet", 2.6), bar(12, 10.8, 8, "blue", 2.6), bar(9, 16.8, 7, "teal", 2.6))
icon("hierarchy", "Hierarchy chart", org("blue"))
icon("arrange", "Arrange children", org("blue"), badge("right", "blue"))
icon("arrange-h", "Arrange children horizontally",
     rect(2, 9, 6, 6, "blue.fill", "blue.line", 1.2), rect(9, 9, 6, 6, "blue.hi", "blue.line", 1.2), rect(16, 9, 6, 6, "blue.hi", "blue.line", 1.2),
     line([(3, 5), (21, 5)], "copper.fill", 1.6), head((22, 5), 0, 2.6, "copper.fill"), head((2, 5), 180, 2.6, "copper.fill"))
icon("arrange-v", "Arrange children vertically",
     rect(9, 2, 6, 6, "blue.fill", "blue.line", 1.2), rect(9, 9, 6, 6, "blue.hi", "blue.line", 1.2), rect(9, 16, 6, 6, "blue.hi", "blue.line", 1.2),
     line([(5, 3), (5, 21)], "copper.fill", 1.6), head((5, 22), 90, 2.6, "copper.fill"), head((5, 2), 270, 2.6, "copper.fill"))
def align(kind):
    xs = {"left": (3, 3, 3), "center": (6, 3.5, 7.5), "right": (9, 3.5, 12)}[kind]
    ws = (12, 17, 9)
    guide = {"left": 2.2, "center": 12, "right": 21.8}[kind]
    s = [line([(guide, 2), (guide, 22)], "copper.fill", 1.4)]
    for (x, w, yy, f) in zip(xs, ws, (4, 10, 16), ("blue.fill", "blue.hi", "blue.fill")):
        s.append(rect(x if kind != "right" else 21 - w, yy, w, 4.2, f, "blue.line", 1.0, 1.1))
    return s
icon("align", "Align children", align("center"))
icon("align-left", "Align children left", align("left"))
icon("align-center", "Align children to the centre", align("center"))
icon("align-right", "Align children right", align("right"))
icon("chart-box", "Chart box template",
     rect(3, 5, 18, 14, "paper", "blue.line", 1.8), rect(3, 5, 18, 4, "blue.fill", "blue.line", 1.8),
     line([(6, 12.5), (17, 12.5)], "slate.hi", 1.6), line([(6, 15.8), (13, 15.8)], "slate.hi", 1.6))
icon("chart-customize", "Customize chart boxes", ICONS["chart-box"]["shapes"], badge("gear", "slate"))
icon("palette", "Chart font and colours: a paint palette",
     ellipse(11.5, 12, 9.5, 8.5, "paper", "ink"), circle(7, 9, 1.9, "red.fill"), circle(11.5, 6.8, 1.9, "gold.fill"), circle(16, 8.8, 1.9, "green.fill"),
     circle(17, 13.6, 1.9, "blue.fill"), circle(13.2, 16.3, 2.3, "white", "ink", 1.2), circle(7.4, 14.6, 1.9, "violet.fill"))
icon("details", "Details pane", window(2.5, 3.5, 19, 17, "blue"), rect(2.5, 13.5, 19, 7, "blue.tint", "blue.line", 1.6), line([(5, 16.5), (12, 16.5)], "blue.fill", 1.5))
icon("details-hide", "Hide the details pane", window(2.5, 3.5, 19, 17, "blue"), rect(4, 14, 16, 5.5, "none", "slate.fill", 0.3, 1.2), badge("x", "slate"))
icon("details-customize", "Customize the details tabs", ICONS["details"]["shapes"], badge("gear", "slate"))
icon("status-bar", "Status bar", window(2.5, 3.5, 19, 17, "slate"), rect(2.5, 17, 19, 3.5, "blue.fill", "blue.line", 1.4), circle(5.5, 18.75, 0.9, "white"))
icon("trace-logic", "Trace Logic: a highlighted chain of activities",
     rect(2, 9.5, 6, 5, "slate.hi", "slate.line", 1.2), rect(9, 3, 6, 5, "copper.fill", "copper.line", 1.2), rect(9, 16, 6, 5, "slate.hi", "slate.line", 1.2), rect(16, 9.5, 6, 5, "copper.fill", "copper.line", 1.2),
     line([(8, 12), (8.5, 12), (8.5, 5.5), (9, 5.5)], "copper.line", 1.5), line([(15, 5.5), (15.5, 5.5), (15.5, 12), (16, 12)], "copper.line", 1.5),
     line([(8.5, 12), (8.5, 18.5), (9, 18.5)], "slate.fill", 1.2))
icon("usage-spreadsheet", "Resource Usage Spreadsheet", table_grid(3, 3, 17, 16, "teal"), badge("person", "teal"))
icon("usage-profile-activity", "Activity Usage Profile: a histogram", histogram("copper"))
icon("usage-profile-resource", "Resource Usage Profile: a resource histogram", histogram("teal", heights=(5, 9, 13, 8, 4)), badge("person", "teal"))
icon("bars", "Bars: the bar styles", rect(2.5, 3, 19, 18, "paper", "ink", 1.8), bar(5, 6, 14, "blue", 2.8), bar(5, 10.6, 10, "green", 2.8), bar(5, 15.2, 12, "red", 2.8), poly([(18, 14.2), (20, 16.6), (18, 19)], "ink"))
icon("timescale", "Time scale: a ruler over a bar",
     rect(2, 4, 20, 7, "copper.tint", "copper.line", 1.4), *[line([(4 + i * 2.5, 4.8), (4 + i * 2.5, 6.8 + (1.6 if i % 2 == 0 else 0))], "copper.line", 1.1) for i in range(7)],
     bar(5, 14.5, 13, "blue", 4))
icon("curtain", "Curtain: a shaded band across the bars", rect(9, 2.5, 7, 19, "gold.tint", "gold.fill", 0.5, 1.2), bar(3, 6, 10, "blue", 3), bar(8, 11.5, 13, "green", 3), bar(5, 17, 9, "red", 3))
icon("spotlight", "Progress Spotlight: the period of interest lit up",
     poly([(9.5, 2), (14.5, 2), (21, 22), (3, 22)], "gold.tint", None), line([(9.5, 2), (3, 22)], "gold.fill", 1.2), line([(14.5, 2), (21, 22)], "gold.fill", 1.2),
     rect(9, 1, 6, 3, "gold.fill", "gold.line", 1.0, 1.0), bar(5, 10, 9, "blue", 3.2), bar(9.5, 16, 10, "green", 3.2))
icon("line-numbers", "Line numbers: rows with a numbered gutter",
     rect(3, 3, 18, 18, "paper", "ink", 1.8), rect(3, 3, 5.5, 18, "copper.tint", "copper.line", 1.8),
     *[line([(5.75, 6.5 + i * 5), (5.75, 8.6 + i * 5)], "copper.line", 1.4) for i in range(3)],
     *[line([(10.5, 7.5 + i * 5), (18.5 - (i % 2) * 3, 7.5 + i * 5)], "slate.hi", 1.6) for i in range(3)])
icon("columns", "Columns: a table with one column picked", table_grid(col=(6.5, 5.8, "blue")), rect(9.5, 3.4, 5.8, 16.2, "none", "copper.fill", 0.4, 1.6))
icon("filter", "Filter by", poly([(3, 4), (21, 4), (14, 12.5), (10, 12.5)], "blue.fill", "blue.line"), rect(10, 12, 4, 8.5, "blue.hi", "blue.line", 0.8), line([(7, 6.4), (17, 6.4)], "white", 1.2))
icon("group-sort", "Group and sort",
     rect(2.5, 3, 13, 4.5, "blue.fill", "blue.line", 1.2), rect(5, 9.5, 10.5, 4, "blue.tint", "blue.line", 1.0), rect(2.5, 15.5, 13, 4.5, "copper.fill", "copper.line", 1.2),
     line([(19.5, 3.5), (19.5, 19.5)], "line", 1.6), head((19.5, 21), 90, 3.2, "line"))
icon("table-font", "Table font and row height",
     line([(3, 15), (7, 3.5), (11, 15)], "blue.fill", 2.2), line([(4.6, 11), (9.4, 11)], "blue.fill", 2.0),
     rect(13, 4, 8.5, 16, "paper", "ink", 1.4), line([(14.5, 8.5), (20, 8.5)], "slate.hi", 1.4), line([(14.5, 12.5), (20, 12.5)], "slate.hi", 1.4), line([(14.5, 16.5), (20, 16.5)], "slate.hi", 1.4))
icon("layout", "Layout", layout_win())
icon("layout-open", "Open a layout", layout_win(), badge("folder", "gold"))
icon("layout-save", "Save the layout", layout_win(), badge("save", "blue"))
icon("layout-save-as", "Save the layout as", layout_win(), badge("pencil", "copper"))
icon("tab-group-h", "New horizontal tab group", window(2.5, 3.5, 19, 17, "blue"), rect(4, 13.2, 16, 6, "blue.tint", "blue.line", 1.0, 1.2), badge("plus", "green"))
icon("tab-group-v", "New vertical tab group", window(2.5, 3.5, 19, 17, "blue"), rect(12.5, 9, 7.5, 10.2, "blue.tint", "blue.line", 1.0, 1.2), badge("plus", "green"))
icon("tab-merge", "Merge tab groups", rect(2, 3, 9, 8, "blue.hi", "blue.line", 1.4), rect(13, 3, 9, 8, "blue.hi", "blue.line", 1.4), rect(5, 14, 14, 8, "blue.fill", "blue.line", 1.4),
     line([(6.5, 11), (9.5, 14)], "copper.fill", 1.6), line([(17.5, 11), (14.5, 14)], "copper.fill", 1.6))
icon("tile-h", "Tile horizontally", rect(3, 2.5, 18, 8.5, "paper", "ink", 1.6), rect(3, 2.5, 18, 2.8, "blue.fill", "blue.line", 1.6), rect(3, 13, 18, 8.5, "paper", "ink", 1.6), rect(3, 13, 18, 2.8, "copper.fill", "copper.line", 1.6))
icon("tile-v", "Tile vertically", rect(2.5, 3, 8.5, 18, "paper", "ink", 1.6), rect(2.5, 3, 8.5, 2.8, "blue.fill", "blue.line", 1.6), rect(13, 3, 8.5, 18, "paper", "ink", 1.6), rect(13, 3, 8.5, 2.8, "copper.fill", "copper.line", 1.6))
icon("zoom-in", "Zoom in", magnifier(), line([(7.3, 10), (12.7, 10)], "blue.line", 1.8), line([(10, 7.3), (10, 12.7)], "blue.line", 1.8))
icon("zoom-out", "Zoom out", magnifier(), line([(7.3, 10), (12.7, 10)], "blue.line", 1.8))
icon("zoom-fit", "Zoom to best fit", magnifier(), line([(6.8, 10), (13.2, 10)], "blue.line", 1.4), poly([(6.2, 10), (8, 8.4), (8, 11.6)], "blue.line"), poly([(13.8, 10), (12, 8.4), (12, 11.6)], "blue.line"))
icon("expand-all", "Expand all groups", line([(7, 9), (7, 19), (11, 19)], "line", 1.3), rect(3, 3, 8, 8, "paper", "blue.line", 1.4), line([(5, 7), (9, 7)], "blue.fill", 1.6), line([(7, 5), (7, 9)], "blue.fill", 1.6),
     rect(11, 16, 10, 6, "blue.fill", "blue.line", 1.2), rect(13, 5, 8, 4, "blue.hi", "blue.line", 1.0))
icon("collapse-all", "Collapse all groups", rect(3, 3, 8, 8, "paper", "blue.line", 1.4), line([(5, 7), (9, 7)], "blue.fill", 1.6), rect(13, 5, 8, 4, "blue.hi", "blue.line", 1.0),
     rect(3, 14, 8, 8, "paper", "blue.line", 1.4), line([(5, 18), (9, 18)], "blue.fill", 1.6), rect(13, 16, 8, 4, "blue.hi", "blue.line", 1.0))
icon("collapse-to", "Collapse to a level", ICONS["collapse-all"]["shapes"][:5], line([(13, 14), (21, 14)], "copper.fill", 1.6), head((17, 21.5), 90, 3, "copper.fill"), line([(17, 15), (17, 19)], "copper.fill", 1.6))
def letter_a(x, y, h, f="blue.fill", sw=2.0):
    return [line([(x, y + h), (x + h * 0.36, y), (x + h * 0.72, y + h)], f, sw), line([(x + h * 0.15, y + h * 0.62), (x + h * 0.57, y + h * 0.62)], f, sw * 0.9)]
icon("text-larger", "Increase text size", letter_a(3, 5, 15), line([(16, 9), (21, 9)], "green.fill", 1.8), line([(18.5, 6.5), (18.5, 11.5)], "green.fill", 1.8))
icon("text-smaller", "Decrease text size", letter_a(3, 8, 12), line([(16, 9), (21, 9)], "red.fill", 1.8))
icon("text-standard", "Standard text size", letter_a(3, 6, 14), line([(15.5, 8), (21, 8)], "slate.line", 1.6), line([(15.5, 12), (21, 12)], "slate.line", 1.6))
icon("contrast", "High contrast", circle(12, 12, 8.8, "paper", "ink", 1.6), poly(arc_pts(12, 12, 8.8, -90, 90), "ink"))
icon("hint", "Hint Help: a speech bubble with a question", rect(2.5, 3.5, 19, 13.5, "blue.fill", "blue.line", 3), poly([(6.5, 16.5), (11, 16.5), (6.5, 21)], "blue.fill", None),
     line([(6.5, 16.5), (6.5, 21), (11, 16.5)], "blue.line", 1.5), arc(12, 8.4, 2.4, 180, 400, "white", 1.8), line([(12, 10.6), (12, 11.7)], "white", 1.8), circle(12, 14, 1.0, "white"))
icon("toolbars-reset", "Reset all toolbars", rect(2, 6, 20, 7, "paper", "ink", 1.6), rect(3.8, 7.8, 3.4, 3.4, "blue.fill", None, 0.6), rect(8.4, 7.8, 3.4, 3.4, "copper.fill", None, 0.6), rect(13, 7.8, 3.4, 3.4, "green.fill", None, 0.6), badge("refresh", "blue"))
icon("network-options", "Activity Network options", ICONS["network"]["shapes"], badge("gear", "slate"))
icon("select-all", "Select all", rect(2.5, 3, 19, 18, "blue.tint", "blue.fill", 1.2, 1.4), *[rect(5, 6 + i * 4.6, 14, 2.8, "blue.fill", None, 0.8) for i in range(3)])

# File (gold folders, slate printer, blue/copper arrows)
icon("file-new", "New: a blank sheet", sheet(), badge("plus", "green"))
icon("file-open", "Open: an opening folder", folder("gold", open_=True))
icon("close-all", "Close all", rect(6, 3, 15, 12, "paper", "ink", 1.6), rect(6, 3, 15, 3.4, "blue.hi", "blue.line", 1.6), rect(2.5, 7, 15, 12, "paper", "ink", 1.6), rect(2.5, 7, 15, 3.4, "blue.fill", "blue.line", 1.6), badge("x", "red"))
icon("print", "Print", rect(6.5, 2.5, 11, 7, "paper", "ink", 1.0), rect(2.5, 8.5, 19, 9, "slate.fill", "slate.line", 2.2), rect(6.5, 13.5, 11, 8, "paper", "ink", 1.0),
     line([(8.5, 16.6), (15.5, 16.6)], "slate.hi", 1.4), line([(8.5, 19), (13.5, 19)], "slate.hi", 1.4), circle(18.3, 11.4, 1.1, "green.hi"))
icon("print-preview", "Print preview", sheet(3, 2, 14, 19), sheet_lines(5.5, 9, 8, 3), badge("find", "blue"))
icon("page-setup", "Page setup", sheet(3, 2, 14, 19), rect(5.5, 5, 9, 13.5, "none", "blue.fill", 0.3, 1.0), badge("gear", "slate"))
def tray(f="slate"):
    return [line([(3.5, 14), (3.5, 20.5), (20.5, 20.5), (20.5, 14)], F(f)["line"], 2.4)]
icon("import", "Import into SAM", tray(), line([(12, 2.5), (12, 11)], "blue.fill", 3.4), poly([(6.5, 10), (17.5, 10), (12, 17)], "blue.fill", "blue.line", 1.0))
icon("export", "Export from SAM", tray(), line([(12, 17), (12, 9)], "copper.fill", 3.4), poly([(6.5, 9.5), (17.5, 9.5), (12, 2.5)], "copper.fill", "copper.line", 1.0))
icon("send", "Send project by e-mail", envelope(), badge("right", "copper"))
icon("mail-settings", "E-mail settings", envelope(), badge("gear", "slate"))
icon("import-codes", "Import codes", tag("violet", 11, 11.5, -45, 0.85), badge("down", "blue"))
icon("import-thresholds", "Import thresholds", gauge(11, 13, 8), badge("down", "blue"))
icon("import-obs", "Import OBS", org("teal", nodes_person=True), badge("down", "blue"))
icon("commit", "Commit changes to the database", cylinder("blue", 3.5, 4, 14, 15), badge("check", "green"))
icon("refresh", "Refresh data", arc_arrow(12, 12, 7.2, 195, 318, "blue.fill", 2.6, 5), arc_arrow(12, 12, 7.2, 15, 138, "blue.fill", 2.6, 5))
icon("report-activity", "Activity report", sheet(), bar(6.5, 9, 6, "blue", 2.4), bar(8.5, 12.5, 7, "green", 2.4), bar(7, 16, 8, "red", 2.4))
icon("source-report", "source report", sheet(), line([(9, 10), (6.8, 13), (9, 16)], "copper.fill", 1.8), line([(12.5, 10), (14.7, 13), (12.5, 16)], "copper.fill", 1.8))
icon("export-source", "Export the original source", sheet(), line([(9, 10), (6.8, 13), (9, 16)], "copper.fill", 1.8), line([(12.5, 10), (14.7, 13), (12.5, 16)], "copper.fill", 1.8), badge("up", "copper"))
def cabinet():
    return [rect(4, 2.5, 15, 18.5, "blue.fill", "blue.line", 2), rect(5.8, 4.5, 11.4, 6.5, "blue.hi", "blue.line", 1, 1.1), rect(5.8, 12.5, 11.4, 6.5, "blue.hi", "blue.line", 1, 1.1),
            line([(9.5, 7.7), (13.5, 7.7)], "white", 1.6), line([(9.5, 15.7), (13.5, 15.7)], "white", 1.6)]
icon("workspace-new", "New workspace", cabinet(), badge("plus", "green"))
icon("workspace-open", "Open workspace", cabinet(), badge("folder", "gold"))
icon("workspace-backup", "Back up the workspace", cabinet(), badge("copy", "teal"))
icon("workspace-admin", "Workspace status, upgrade and restore", cabinet(), badge("gear", "slate"))
icon("open-shared", "Open a shared project", folder("blue", open_=True), badge("share", "teal"))
icon("exit", "Exit SAM", rect(3, 3, 11, 18, "slate.tint", "slate.line", 1.4), poly([(3, 3), (10, 5), (10, 22.5), (3, 21)], "slate.fill", "slate.line", 1.4), circle(8.4, 13, 0.9, "white"),
     line([(13, 12.5), (20, 12.5)], "red.fill", 2.4), head((22, 12.5), 0, 4, "red.fill"))

# Edit
icon("undo", "Undo", line([(9, 20.5)] + arc_pts(13.5, 14, 6.5, 90, -90) + [(7, 7.5)], "blue.fill", 2.6), head((2.8, 7.5), 180, 5, "blue.fill"))
icon("redo", "Redo", line([(15, 20.5)] + arc_pts(10.5, 14, 6.5, 90, 270) + [(17, 7.5)], "blue.fill", 2.6), head((21.2, 7.5), 0, 5, "blue.fill"))
icon("cut", "Cut", line([(8, 3), (14.5, 14.5)], "slate.line", 2), line([(16, 3), (9.5, 14.5)], "slate.line", 2),
     circle(7.5, 17.5, 3.4, "copper.tint", "copper.fill", 2.2), circle(16.5, 17.5, 3.4, "copper.tint", "copper.fill", 2.2))
icon("copy", "Copy", rect(8, 2.5, 12.5, 15, "blue.tint", "blue.line", 1.6), rect(3.5, 6.5, 12.5, 15, "paper", "blue.line", 1.6), sheet_lines(6, 11, 7.5, 3, color="blue.hi"))
icon("paste", "Paste", clipboard("copper"))
icon("add", "Add", circle(12, 12, 9, "green.fill", "green.line"), line([(7.5, 12), (16.5, 12)], "white", 2.6), line([(12, 7.5), (12, 16.5)], "white", 2.6))
icon("delete", "Delete", rect(4, 4.5, 16, 3, "red.fill", "red.line", 1.0), rect(9.5, 2.5, 5, 2.4, "red.line", None, 0.6),
     poly([(5.5, 8), (18.5, 8), (17.2, 21.5), (6.8, 21.5)], "red.hi", "red.line"), line([(9.6, 11), (9.9, 18.5)], "white", 1.5), line([(14.4, 11), (14.1, 18.5)], "white", 1.5))
icon("dissolve", "Dissolve an activity, keeping its logic",
     bar(2, 4, 6, "blue"), bar(16, 16.5, 6, "green"), rect(8.5, 10.2, 7, 3.6, "none", "red.fill", 1.0, 1.2),
     line([(8, 5.8), (12, 5.8), (12, 18.3), (14.2, 18.3)], "copper.fill", 1.4), head((16, 18.3), 0, 2.8, "copper.fill"))
icon("renumber", "Renumber activity IDs", rect(3, 3, 15, 17, "paper", "ink", 1.8),
     *[rect(5, 6 + i * 4.6, 2.2 + i * 1.8, 2.6, "violet.fill", None, 0.5) for i in range(3)], *[line([(11.5, 7.3 + i * 4.6), (15.5, 7.3 + i * 4.6)], "slate.hi", 1.4) for i in range(3)],
     badge("refresh", "violet"))
icon("assign-resources", "Assign resources", person(10, 7, 1.0, "teal"), badge("plus", "green"))
icon("assign-codes", "Assign activity codes", tag("violet", 10.5, 10.5, -45, 0.82), badge("plus", "green"))
icon("assign-predecessors", "Assign predecessors: logic into the activity",
     bar(10, 9.5, 11, "blue", 5), line([(2, 4), (5.5, 4), (5.5, 12), (7.2, 12)], "copper.fill", 1.8), head((10, 12), 0, 3.6, "copper.fill"), rect(1, 2.5, 4, 3, "slate.hi", "slate.line", 0.8, 1.0))
icon("assign-successors", "Assign successors: logic out of the activity",
     bar(3, 9.5, 11, "blue", 5), line([(14, 12), (17.5, 12), (17.5, 17.5), (19, 17.5)], "copper.fill", 1.8), head((22, 17.5), 0, 3.6, "copper.fill"), rect(19, 19.5, 4, 3, "slate.hi", "slate.line", 0.8, 1.0))
icon("assign-steps", "Assign step templates", checklist("green", 3, 2), badge("plus", "green"))
def chain(c1, c2, f):
    return [line(rot([(c1[0] - 4, c1[1] - 2), (c1[0] + 3, c1[1] - 2), (c1[0] + 3, c1[1] + 2), (c1[0] - 4, c1[1] + 2), (c1[0] - 4, c1[1] - 2)], -45, c1), F(f)["fill"], 2.4),
            line(rot([(c2[0] - 3, c2[1] - 2), (c2[0] + 4, c2[1] - 2), (c2[0] + 4, c2[1] + 2), (c2[0] - 3, c2[1] + 2), (c2[0] - 3, c2[1] - 2)], -45, c2), F(f)["line"], 2.4)]
icon("link", "Link activities", chain((9, 15), (15, 9), "blue"))
icon("unlink", "Unlink activities", chain((7.5, 16.5), (16.5, 7.5), "blue"), line([(10.5, 8.5), (12, 10.5)], "red.fill", 1.6), line([(13.5, 15.5), (12, 13.5)], "red.fill", 1.6))
icon("find", "Find", magnifier(10, 10, 6.2))
icon("find-next", "Find next", magnifier(9.5, 9.5, 5.8), badge("right", "blue"))
icon("replace", "Replace", rect(2.5, 3, 8, 8, "blue.fill", "blue.line", 1.6), rect(13.5, 13, 8, 8, "copper.fill", "copper.line", 1.6),
     line([(6.5, 13.5), (6.5, 17), (10.5, 17)], "line", 1.6), head((13, 17), 0, 3, "line"))
icon("select-by-wbs", "Select activities by WBS", wbs_rows(), badge("check", "blue"))
icon("spell-check", "Spell check", sheet(3, 2, 14, 19), line([(5.5, 9), (13, 9)], "slate.hi", 1.6),
     line([(5.5, 12.5), (6.6, 11.5), (7.7, 12.5), (8.8, 11.5), (9.9, 12.5), (11, 11.5), (12.1, 12.5)], "red.fill", 1.3), badge("check", "green"))
icon("user-preferences", "User preferences", person(10, 7, 1.0, "teal"), badge("gear", "slate"))
def cut_wbs(): return ICONS["cut"]["shapes"]

# Project
icon("baseline", "Baseline: current bar over its baseline", bar(3, 5, 13, "blue", 4.5), rect(6, 12.5, 15, 3.4, "gold.fill", "gold.line", 1.0, 1.1), line([(3, 19.5), (21, 19.5)], "slate.hi", 1.2))
icon("baseline-assign", "Assign baselines", ICONS["baseline"]["shapes"][:2], badge("link", "blue"))
icon("baseline-maintain", "Maintain baselines", ICONS["baseline"]["shapes"][:2], badge("gear", "slate"))
icon("baseline-compare", "Baseline comparison", bar(2.5, 4, 11, "blue", 4), rect(8, 10.5, 13, 3.4, "gold.fill", "gold.line", 1.0, 1.1),
     line([(5, 18.5), (19, 18.5)], "copper.fill", 1.6), head((21, 18.5), 0, 3, "copper.fill"), head((3, 18.5), 180, 3, "copper.fill"))
icon("issue", "Issues", flag("red"))
icon("issue-navigator", "Issue navigator", flag("red", 4, 2.5), badge("find", "blue"))
icon("risk", "Risks", triangle_warn("gold"))
icon("threshold", "Thresholds", gauge())
icon("threshold-monitor", "Monitor thresholds", gauge(11, 13, 8), badge("eye", "blue"))
icon("documents", "Work products and documents", sheet(7, 1.5, 13.5, 18), sheet(3.5, 4.5, 13.5, 18), sheet_lines(6, 12, 8, 3))
icon("project-default", "Set the default project", folder("blue"), badge("star", "gold"))
icon("performance-inputs", "Performance inputs", curve_s(f="blue"), badge("pencil", "copper"))
icon("earned-cost", "Earned cost", curve_s(f="green"), badge("coin", "gold"))
icon("earned-value", "WBS earned value", curve_s(f="gold"), curve_s(4, 19, 16, 11, "green")[1:])

# Enterprise dictionaries (violet codes, gold money, teal people)
icon("codes-activity", "Activity codes", tag(), badge("bars", "copper"))
icon("codes-project", "Project codes", tag(), badge("folder", "blue"))
icon("codes-resource", "Resource codes", tag(), badge("person", "teal"))
icon("codes-role", "Role codes", tag(), badge("person", "violet"))
icon("codes-assignment", "Assignment codes", tag(), badge("link", "teal"))
icon("codes-global", "Global and EPS activity codes", tag(), badge("globe", "blue"))
icon("udf", "User defined fields", rect(2.5, 6, 19, 12, "violet.tint", "violet.line", 2), rect(5, 9.5, 14, 5, "paper", "violet.fill", 0.8, 1.2),
     line([(7, 12), (12, 12)], "slate.hi", 1.6), line([(14.5, 10.3), (14.5, 13.7)], "violet.line", 1.4))
icon("calendar", "Calendars", calendar())
icon("calendar-company", "Company calendars", calendar(), badge("globe", "blue"))
icon("calendar-financial", "Financial period calendars", calendar(top="gold", mark="gold"), badge("coin", "gold"))
icon("shifts", "Resource shifts: day and night on a clock", circle(12, 12, 9, "paper", "teal.line", 1.6), poly([(12, 12)] + arc_pts(12, 12, 7.4, -90, 90), "teal.hi", None),
     line([(12, 6.5), (12, 12), (16, 14)], "ink", 1.8), circle(12, 12, 1.2, "ink"))
icon("steps", "Activity step templates", checklist())
icon("cost-accounts", "Cost accounts", coins_stack())
icon("currencies", "Currencies", coin(9, 9, 6.5, "gold"), coin(15, 15, 6.5, "copper"))
def money_bag(f="gold"):
    k = F(f)
    return [circle(12, 14.5, 7.5, k["fill"], k["line"]), poly([(9, 3), (15, 3), (13.4, 7.8), (10.6, 7.8)], k["hi"], k["line"], 1.2), line([(9.3, 7.9), (14.7, 7.9)], k["line"], 1.6),
            line([(12, 11), (12, 18)], "white", 1.8), arc(12, 14.5, 2.2, 200, 340, "white", 1.4)]
icon("funding", "Funding sources", money_bag())
icon("funding-project", "Project funding sources", money_bag(), badge("folder", "blue"))
icon("budget", "Project budget and spending", histogram("gold", 3, 20, (5, 9, 7, 12, 10)), coin(18.5, 6, 4, "gold"))
icon("curves", "Resource curves", line([(2.5, 2.5), (2.5, 20.5), (21.5, 20.5)], "line", 1.4),
     line([(3.5 + 17 * t, 20 - 15 * math.exp(-((t - 0.45) ** 2) / 0.035)) for t in [i / 20 for i in range(21)]], "teal.fill", 2.4))
icon("report-cost", "Cost account and expense category reports", sheet(), sheet_lines(6.5, 9, 7, 3), badge("coin", "gold"))
icon("units", "Units of measure: a ruler", poly(rot([(3, 9), (21, 9), (21, 15), (3, 15)], -30, (12, 12)), "copper.fill", "copper.line"),
     *[line(rot([(5 + i * 2.6, 9.4), (5 + i * 2.6, 11.6 + (1.2 if i % 2 == 0 else 0))], -30, (12, 12)), "white", 1.2) for i in range(7)])

# Tools (copper runs the schedule)
icon("schedule", "Schedule (F9): run the CPM over the bars", gantt_bars(2, 3, colors=("blue", "green", "red")), badge("play", "copper"))
icon("level", "Level resources: the histogram brought under its limit", histogram("teal", 3, 20, (6, 10, 10, 9, 7), 3.0), line([(2, 9), (22, 9)], "copper.fill", 1.8, dash=[2.4, 1.6]))
icon("check-schedule", "Check schedule report", clipboard("blue"), badge("check", "green"))
icon("project-checker", "Project checker", folder("blue"), badge("check", "green"))
icon("global-change", "Global change: many rows changed at once", *[rect(2.5, 3 + i * 5.2, 14, 3.6, "blue.hi" if i % 2 else "blue.fill", "blue.line", 0.8, 1.0) for i in range(3)], badge("pencil", "copper"))
icon("global-change-spec", "Global change specification", sheet(), sheet_lines(6.5, 9, 7, 3), badge("pencil", "copper"))
icon("global-change-rules", "Global change rules", *[rect(2.5, 3 + i * 5.2, 14, 3.6, "blue.hi" if i % 2 else "blue.fill", "blue.line", 0.8, 1.0) for i in range(3)], badge("gear", "slate"))
icon("reflection", "Reflections: a working copy of a project", folder("blue", x=1.5, y=3, w=11, h=10), folder("copper", x=11.5, y=11, w=11, h=10),
     line([(16, 4.5), (17, 4.5), (17, 8.5)], "line", 1.4), head((17, 10.5), 90, 2.6, "line"))
icon("apply-actuals", "Apply actuals", bar(3, 5, 10, "blue", 4.5), bar(13, 5, 8, "green", 4.5), *dd_line(13, 1.5, 21), badge("check", "green"))
icon("update-progress", "Update progress", bar(2.5, 6, 9, "blue", 5), bar(11.5, 6, 9.5, "green", 5), *dd_line(11.5, 2, 21.5), badge("refresh", "copper"))
icon("summarize", "Summarize project", *[bar(3 + i * 1.5, 3 + i * 4.3, 7 + (i % 2) * 3, ("blue", "green", "red")[i], 2.6) for i in range(3)], line([(3, 17), (21, 17)], "ink", 1.2),
     rect(3, 18.5, 18, 3.6, "slate.line", None, 0.6))
icon("top-down", "Top down estimation", org("blue"), line([(21.5, 3), (21.5, 9)], "copper.fill", 1.8), head((21.5, 11.5), 90, 3, "copper.fill"))
icon("recalc-costs", "Recalculate assignment costs", coin(10, 10, 7.5), badge("refresh", "blue"))
icon("schedule-compare", "Schedule comparison", rect(2, 3, 9, 14, "paper", "ink", 1.4), rect(13, 7, 9, 14, "paper", "ink", 1.4),
     bar(3.5, 6, 5, "blue", 2.2), bar(5, 10, 5, "green", 2.2), bar(14.5, 10, 6, "blue", 2.2), bar(16, 14, 4.5, "red", 2.2), line([(9, 20), (11.5, 20)], "copper.fill", 1.6), line([(11.5, 4), (14, 4)], "copper.fill", 1.6))
icon("jobs", "Job services", gear(10.5, 10.5, 5.6), badge("clock", "blue"))
icon("reports", "Reports", sheet(), rect(6.5, 13, 2.4, 5.5, "blue.fill", None, 0.4), rect(9.8, 9.5, 2.4, 9, "copper.fill", None, 0.4), rect(13.1, 11.5, 2.4, 7, "green.fill", None, 0.4))
icon("publish-web", "Publish the project website", globe(), badge("up", "copper"))

# Admin (slate settings, gold money, teal people)
icon("admin-preferences", "Admin preferences: settings sliders", rect(2.5, 3, 19, 18, "slate.tint", "slate.line", 2),
     *[line([(6.5 + i * 5.5, 6), (6.5 + i * 5.5, 18)], "slate.line", 1.4) for i in range(3)],
     rect(4.7, 12.5, 3.6, 3.2, "blue.fill", "blue.line", 0.8, 1.0), rect(10.2, 7.5, 3.6, 3.2, "copper.fill", "copper.line", 0.8, 1.0), rect(15.7, 14, 3.6, 3.2, "green.fill", "green.line", 0.8, 1.0))
icon("admin-categories", "Admin categories", tag("violet", 9.5, 9.5, -45, 0.62), tag("blue", 13.5, 13.5, -45, 0.62), badge("gear", "slate"))
icon("accounts", "SAM accounts: an ID card", rect(2, 5, 20, 14, "blue.tint", "blue.line", 2), person(7.5, 9, 0.55, "teal"), line([(12.5, 10), (19, 10)], "blue.fill", 1.6), line([(12.5, 13.5), (17, 13.5)], "slate.hi", 1.6))
def shield(f="blue"):
    k = F(f)
    return [poly([(12, 2.5), (20, 5.5), (20, 12), (17.5, 17.5), (12, 21.5), (6.5, 17.5), (4, 12), (4, 5.5)], k["fill"], k["line"])]
icon("security", "Users and global profiles", shield(), person(12, 8.5, 0.58, "teal", stroke=False))
icon("exchange-templates", "Exchange templates", sheet(), line([(6.5, 11), (14, 11)], "blue.fill", 1.8), head((16, 11), 0, 3, "blue.fill"), line([(14.5, 16), (7, 16)], "copper.fill", 1.8), head((5, 16), 180, 3, "copper.fill"))
icon("project-access", "Project access", folder("blue"), badge("lock", "gold"))
icon("db-settings", "Database connection settings", cylinder("blue", 3.5, 4, 14, 15), badge("gear", "slate"))
icon("db-open", "Open a database", cylinder("slate", 3.5, 4, 14, 15), badge("folder", "gold"))
icon("project-copy", "Copy or delete a project", folder("blue", x=1.5, y=2.5, w=15, h=12), folder("blue", x=6.5, y=9, w=15, h=12))
icon("offline", "Work offline", ellipse(11, 13, 9, 6, "slate.hi", "slate.line"), circle(8, 10, 4, "slate.hi", None), circle(13.5, 9, 4.8, "slate.hi", None),
     arc(13.5, 9, 4.8, 190, 340, "slate.line"), arc(8, 10, 4, 160, 260, "slate.line"), badge("slash", "red"))
icon("history", "Project revision history", circle(12, 12, 8.6, "paper", "blue.line", 1.6), line([(12, 7), (12, 12), (15.5, 14)], "blue.fill", 2), arc_arrow(12, 12, 8.6, 250, 175, "copper.fill", 2.2, 4))

# Help
icon("help-local", "Local help: a book", poly([(12, 5.5), (21.5, 3.5), (21.5, 18), (12, 20.5)], "blue.fill", "blue.line"), poly([(12, 5.5), (2.5, 3.5), (2.5, 18), (12, 20.5)], "blue.hi", "blue.line"),
     arc(16.8, 9.6, 1.8, 180, 400, "white", 1.4), line([(16.8, 11.4), (16.8, 12.6)], "white", 1.4), circle(16.8, 14.6, 0.8, "white"))
icon("help-online", "Online help", globe(), badge("question", "blue"))
icon("whats-new", "What's new: a bright star",
     poly([(12 + 3.6 * math.cos(math.radians(-54 + i * 72)), 12.5 + 3.6 * math.sin(math.radians(-54 + i * 72))) for i in range(5)], "gold.fill", None),
     *[poly([(12 + 9.6 * math.cos(math.radians(-90 + i * 72)), 12.5 + 9.6 * math.sin(math.radians(-90 + i * 72))),
             (12 + 3.6 * math.cos(math.radians(-54 + i * 72)), 12.5 + 3.6 * math.sin(math.radians(-54 + i * 72))),
             (12 + 3.6 * math.cos(math.radians(-126 + i * 72)), 12.5 + 3.6 * math.sin(math.radians(-126 + i * 72)))], "gold.fill", None) for i in range(5)],
     line([(12 + (9.6 if i % 2 == 0 else 3.6) * math.cos(math.radians(-90 + i * 36)), 12.5 + (9.6 if i % 2 == 0 else 3.6) * math.sin(math.radians(-90 + i * 36))) for i in range(11)], "gold.line", 1.3))
icon("about", "About SAM", circle(12, 12, 9, "blue.fill", "blue.line"), line([(12, 10.5), (12, 17)], "white", 2.4), circle(12, 7, 1.4, "white"))
# A dialog's own icon buttons: a check, a cross and a
# question mark on a round face, the Add icon's form.
icon("ok", "Select / OK: a check", circle(12, 12, 9, "green.fill", "green.line"), line([(7.6, 12.4), (10.6, 15.4), (16.6, 9)], "white", 2.6))
icon("cancel", "Cancel: a cross", circle(12, 12, 9, "red.fill", "red.line"), line([(8.6, 8.6), (15.4, 15.4)], "white", 2.6), line([(15.4, 8.6), (8.6, 15.4)], "white", 2.6))
icon("help", "Help: a question mark", circle(12, 12, 9, "blue.fill", "blue.line"), arc(12, 9.6, 2.7, 180, 400, "white", 2.2), line([(12, 12.4), (12, 13.6)], "white", 2.2), circle(12, 16.8, 1.3, "white"))

# The command column's own icons (r16 kit; the Filters window pattern): Apply, Modify, Make Global and Copy as layout.
icon("apply", "Apply: show the change, keep the window open", sheet(), sheet_lines(6.5, 9, 7, 3), badge("check", "green"))
icon("modify", "Modify: open the selected row to change it", rect(2.5, 4, 17, 14.5, "paper", "blue.line", 1.4), rect(2.5, 4, 17, 3.6, "blue.fill", "blue.line", 1.0), *sheet_lines(5.5, 11, 8, 2), badge("pencil", "copper"))
icon("make-global", "Make global: share this row with every project", globe(), badge("up", "teal"))
icon("copy-as-layout", "Copy as layout: turn this into a layout of its own", rect(2.5, 4, 17, 14.5, "paper", "blue.line", 1.4), rect(2.5, 4, 17, 3.6, "violet.fill", "violet.line", 1.0), *sheet_lines(5.5, 11, 8, 2), badge("copy", "teal"))

# Details, WBS moves, merge
def move(dir_):
    s = wbs_rows(f=("slate", "slate", "slate"))
    for sh in s:
        if sh["t"] == "rect":
            sh["fill"], sh["stroke"] = "slate.tint", "slate.hi"
    arrow = {"up": ((19, 20), (19, 6), 270), "down": ((19, 4), (19, 18), 90), "left": ((21, 12), (7, 12), 180), "right": ((3, 12), (17, 12), 0),
             "first": ((19, 20), (19, 7), 270), "last": ((19, 4), (19, 17), 90)}[dir_]
    s += [line([arrow[0], arrow[1]], "blue.fill", 2.6), head((arrow[1][0] + 3.5 * math.cos(math.radians(arrow[2])), arrow[1][1] + 3.5 * math.sin(math.radians(arrow[2]))), arrow[2], 5, "blue.fill")]
    if dir_ == "first":
        s.append(line([(15, 2), (23, 2)], "blue.line", 1.8))
    if dir_ == "last":
        s.append(line([(15, 22), (23, 22)], "blue.line", 1.8))
    return s
for d in ("up", "down", "left", "right", "first", "last"):
    icon(f"move-{d}", f"Move the WBS element {d}", move(d))
icon("wbs-merge", "Merge or delete a WBS element", rect(2, 3, 8, 5, "copper.fill", "copper.line", 1.2), rect(2, 16, 8, 5, "copper.fill", "copper.line", 1.2), rect(14, 9.5, 8, 5, "blue.fill", "blue.line", 1.2),
     line([(10, 5.5), (12, 5.5), (12, 12), (14, 12)], "line", 1.4), line([(10, 18.5), (12, 18.5), (12, 12)], "line", 1.4))

# Check schedule views (bars on a timeline, a red or gold mark on the problem)
def cs(*parts):
    return list(parts)
icon("cs-thresholds", "Check schedule thresholds", gauge(11, 13, 8), badge("gear", "slate"))
icon("cs-relationship-type", "Relationship type", bar(5, 4.5, 11, "blue"), bar(5, 15.5, 15, "green"),
     line([(5, 6.3), (2.5, 6.3), (2.5, 17.3), (3, 17.3)], "copper.fill", 1.6), head((5.2, 17.3), 0, 2.6, "copper.fill"),
     line([(16, 6.3), (21.5, 6.3), (21.5, 13)], "violet.fill", 1.6), head((21.5, 15.4), 90, 2.6, "violet.fill"))
icon("cs-logic", "Logic: activities missing a link", bar(3, 4, 8, "blue"), bar(9, 10.2, 8, "green"), bar(13, 16.5, 8, "green"),
     line([(11, 5.8), (13, 5.8), (13, 10)], "line", 1.3), circle(21.5, 18.3, 2, "paper", "red.fill", 1.6))
icon("cs-negative-lag", "Negative lags", bar(3, 4.5, 12, "blue"), bar(9, 15.5, 12, "green"), line([(15, 10.5), (11, 10.5)], "red.fill", 1.8), head((9, 10.5), 180, 3, "red.fill"), badge("minus", "red"))
icon("cs-positive-lag", "Positive lags", bar(2, 4.5, 8, "blue"), bar(14, 15.5, 8, "green"), line([(10, 10.5), (12, 10.5)], "green.fill", 1.8), head((14, 10.5), 0, 3, "green.fill"), badge("plus", "green"))
icon("cs-long-lag", "Long lags", bar(1.5, 4.5, 5, "blue"), bar(18, 15.5, 4.5, "green"), line([(7, 10.5), (16, 10.5)], "copper.fill", 1.8, dash=[2.2, 1.4]), head((18.2, 10.5), 0, 3, "copper.fill"))
icon("cs-hard-constraint", "Hard constraints", bar(3, 6, 13, "blue", 5), line([(3, 3), (3, 14)], "red.fill", 1.8), badge("lock", "red"))
icon("cs-soft-constraint", "Soft constraints", bar(3, 6, 13, "blue", 5), line([(3, 3), (3, 14)], "gold.fill", 1.8), badge("lock", "gold"))
icon("cs-large-float", "Large float", bar(2, 6, 8, "green", 5), line([(10.5, 8.5), (21, 8.5)], "green.fill", 1.6, dash=[2, 1.4]), line([(21.5, 5.5), (21.5, 11.5)], "green.line", 1.6), badge("up", "green"))
icon("cs-negative-float", "Negative float", bar(9, 6, 12, "red", 5), line([(8.5, 8.5), (2.5, 8.5)], "red.fill", 1.6, dash=[2, 1.4]), line([(2, 5.5), (2, 11.5)], "red.line", 1.6), badge("minus", "red"))
icon("cs-large-duration", "Large durations", bar(2, 10, 20, "blue", 5), line([(4, 5), (20, 5)], "copper.fill", 1.6), head((22, 5), 0, 3, "copper.fill"), head((2, 5), 180, 3, "copper.fill"))
icon("cs-progress-before-dd", "Invalid progress date before the data date", bar(2, 8, 9.5, "green", 5), *dd_line(13, 2, 21.5), badge("bang", "red"))
icon("cs-progress-after-dd", "Invalid progress date after the data date", *dd_line(8, 2, 21.5), bar(9.5, 8, 11, "blue", 5), badge("bang", "red"))
icon("cs-no-resources-cost", "No resources and no cost", person(8, 5.5, 0.72, "teal"), coin(16, 9, 4.6), badge("slash", "red"))
icon("cs-late", "Late activities", bar(2, 7, 14, "red", 5), badge("clock", "red"))
icon("cs-missing-baseline", "Activities missing in the assigned baseline", bar(3, 5, 14, "blue", 4.5), rect(3, 12, 14, 3.6, "none", "gold.fill", 1.0, 1.3), badge("question", "gold"))
icon("cs-dangling-start", "Dangling start", bar(7, 9, 14, "blue", 5), line([(2, 11.5), (6.5, 11.5)], "line", 1.4), circle(3, 11.5, 2.2, "paper", "red.fill", 1.8))
icon("cs-dangling-finish", "Dangling finish", bar(3, 9, 14, "blue", 5), line([(17.5, 11.5), (21, 11.5)], "line", 1.4), circle(21, 11.5, 2.2, "paper", "red.fill", 1.8))

# Table row types (drawn in the ID column)
icon("row-eps", "Row: EPS node", rect(3, 4, 18, 16, "blue.fill", "blue.line", 3), line([(7.5, 9), (16.5, 9)], "white", 1.8), line([(7.5, 13), (16.5, 13)], "white", 1.8), line([(7.5, 17), (12.5, 17)], "white", 1.8))
icon("row-project", "Row: project", folder("blue"))
icon("row-wbs", "Row: WBS element", rect(3, 5, 18, 14, "copper.fill", "copper.line", 2), rect(6.5, 8.5, 11, 3, "white", None, 0.6), rect(9.5, 13, 8, 3, "copper.hi", None, 0.6))
icon("row-activity", "Row: task activity", rect(2.5, 8, 19, 8, "green.fill", "green.line", 2))
icon("row-critical", "Row: critical activity", rect(2.5, 8, 19, 8, "red.fill", "red.line", 2))
icon("row-milestone", "Row: milestone", poly([(12, 3.5), (20.5, 12), (12, 20.5), (3.5, 12)], "line", None))

# ---------------------------------------------------------------- the app mark
def vg(top, bottom, at=100):
    """A vertical two-stop gradient token for fixed-colour art (the app mark): `top` down to `bottom` at `at` per cent of the height."""
    return f"vg:{top}:{bottom}:{at}"

def app_mark(small=False):
    """Sam Scheduler's own mark, Depth version: a Sam blue tile with a soft rim and a darker base;
    three schedule bars joined by a start-to-start link on the left and a finish-to-finish link on the right trace an S for Sam,
    ending in a copper bar and a milestone; each bar and the milestone sits on a darker under-edge; the links are cut into the tile.
    Drawn from design/logo-20261122/claude/make.py treatment C. Original; nothing taken from the standard artwork."""
    if small:
        s = [rect(1, 1.8, 22, 22, "#0c3347", None, 5), rect(1, 1, 22, 22, "#2370a0", None, 5)]
        for x, y, face, edge in ((8, 4.3, "#ffffff", "#9db9cc"), (4, 10, "#ffffff", "#9db9cc"), (8, 15.7, "#f0a057", "#a3561d")):
            s += [rect(x, y + 0.8, 12, 4, edge, None, 1.6), rect(x, y, 12, 4, face, None, 1.6)]
        return s
    f = 24 / 256
    def sc(pts):
        return [(x * f, y * f) for x, y in pts]
    def rr(x, y, w, h, r, fill):
        return rect(x * f, y * f, w * f, h * f, fill, None, r * f)
    def rim(side):
        r, a, z = 52, 14, 242
        if side == "top":
            pts = [(a, 130), (a, a + r)] + arc_pts(a + r, a + r, r, 180, 270)[1:-1] + [(a + r, a), (z - r, a)] + arc_pts(z - r, a + r, r, 270, 360)[1:-1] + [(z, a + r), (z, 130)]
            return line(sc(pts), "#5a98c2", 4 * f)
        pts = [(a, 130), (a, z - r)] + arc_pts(a + r, z - r, r, 180, 90)[1:-1] + [(a + r, z), (z - r, z)] + arc_pts(z - r, z - r, r, 90, 0)[1:-1] + [(z, z - r), (z, 130)]
        return line(sc(pts), "#14465f", 4 * f)
    s = [rr(12, 18, 232, 232, 54, "#0c3347"), rr(12, 12, 232, 232, 54, vg("#2a7bb0", "#18516e")), rim("top"), rim("bottom")]
    # links: left one runs from the top bar's left end down to the middle bar, right one from the middle bar's right end down to the bottom bar
    left = [(92, 70), (74, 70)] + arc_pts(74, 80, 10, 270, 180)[1:-1] + [(64, 80), (64, 100)]
    right = [(164, 130), (184, 130)] + arc_pts(184, 140, 10, 270, 360)[1:-1] + [(194, 140), (194, 160)]
    for pts in (left, right):
        s.append(line(sc(pts), "#0f4561", 10 * f))
    for pts in (left, right):
        s.append(line(sc([(x, y - 4) for x, y in pts]), "#9fd0f0", 5 * f))
    for x, y, w, h, face_top, face_bot, edge in ((88, 46, 124, 40, "#ffffff", "#eaf3f9", "#9db9cc"), (44, 106, 124, 40, "#ffffff", "#eaf3f9", "#9db9cc"),
                                                 (88, 166, 124, 40, "#f7bd82", "#e8893d", "#a3561d")):
        s += [rr(x, y + 7, w, h, 10, edge), rr(x, y, w, h, 10, vg(face_top, face_bot))]
    cx, cy, d = 58, 186, 21
    s += [poly(sc([(cx, cy - d + 7), (cx + d, cy + 7), (cx, cy + d + 7), (cx - d, cy + 7)]), "#9db9cc", None), poly(sc([(cx, cy - d), (cx + d, cy), (cx, cy + d), (cx - d, cy)]), "#ffffff", None)]
    return s

# ---------------------------------------------------------------- command map
CMD_ICON = {
    "New": "file-new", "Open": "file-open", "CloseAll": "close-all", "Import": "import", "Export": "export", "SendProject": "send",
    "ImportCodesXer": "import-codes", "ImportCodesXml": "import-codes", "ImportThresholdsXer": "import-thresholds",
    "ImportObsXer": "import-obs", "ImportObsXml": "import-obs", "ProjectPortfolios": "portfolio", "Commit": "commit", "Refresh": "refresh",
    "ActivityReport": "report-activity", "SourceReport": "source-report", "ExportSource": "export-source",
    "NewWorkspace": "workspace-new", "OpenWorkspace": "workspace-open", "BackupWorkspace": "workspace-backup", "WorkspaceAdmin": "workspace-admin",
    "OpenShared": "open-shared", "Exit": "exit", "Undo": "undo", "Redo": "redo", "CutActivities": "cut", "CopyActivities": "copy", "PasteActivities": "paste", "FillDown": "move-down",
    "CutWbs": "cut", "CopyWbs": "copy", "PasteWbs": "paste", "Add": "add", "Delete": "delete", "DissolveActivity": "dissolve", "RenumberActivities": "renumber",
    "AssignResources": "assign-resources", "AssignActivityCodes": "assign-codes", "AssignPredecessors": "assign-predecessors",
    "AssignSuccessors": "assign-successors", "AssignStepTemplates": "assign-steps", "LinkActivities": "link", "UnlinkActivities": "unlink",
    "SelectAll": "select-all", "Find": "find", "FindNext": "find-next", "Replace": "replace", "SelectByWbs": "select-by-wbs", "SpellCheck": "spell-check",
    "UserPreferences": "user-preferences", "MailSettings": "mail-settings", "SaveLayout": "layout-save", "SaveLayoutAs": "layout-save-as",
    "ShowTable": "table", "ShowGantt": "gantt", "NetworkView": "network", "VisualizerView": "visualizer", "HierarchyChart": "hierarchy",
    "UsageSpreadsheet": "usage-spreadsheet", "CustomizeDetails": "details-customize", "ProgressSpotlight": "spotlight",
    "TabGroupHorizontal": "tab-group-h", "TabGroupVertical": "tab-group-v", "TabGroupMerge": "tab-merge", "TileHorizontally": "tile-h", "TileVertically": "tile-v",
    "LineNumbers": "line-numbers", "ScheduleViewThresholds": "cs-thresholds", "NetworkOptions": "network-options", "HideDetails": "details-hide",
    "ShowDetails": "details", "ToggleDetails": "details", "ActivityDetails": "details", "ShowTraceLogic": "trace-logic", "ChartCustomize": "chart-customize",
    "ChartFontColors": "palette", "ToggleHints": "hint", "ToggleStatusBar": "status-bar", "ZoomIn": "zoom-in", "ZoomOut": "zoom-out", "ZoomFit": "zoom-fit",
    "ExpandAll": "expand-all", "CollapseAll": "collapse-all", "CollapseTo": "collapse-to", "TextSizeUp": "text-larger", "TextSizeDown": "text-smaller",
    "TextSizeStandard": "text-standard", "HighContrast": "contrast", "ResetToolbars": "toolbars-reset", "AssignmentsWindow": "assignments",
    "AssignBaselines": "baseline-assign", "MaintainBaselines": "baseline-maintain", "Issues": "issue", "Risks": "risk", "Thresholds": "threshold",
    "WorkProducts": "documents", "SetDefaultProject": "project-default", "BaselineComparison": "baseline-compare", "PerformanceInputs": "performance-inputs",
    "EarnedCost": "earned-cost", "Eps": "eps", "Tracking": "tracking", "Roles": "roles", "EnterpriseObs": "obs", "ResourceCodes": "codes-resource",
    "ProjectCodes": "codes-project", "ActivityCodes": "codes-activity", "CompanyCodes": "codes-global", "RoleCodes": "codes-role",
    "AssignmentCodes": "codes-assignment", "UserDefinedFields": "udf", "Calendars": "calendar", "CompanyCalendars": "calendar-company",
    "ResourceShifts": "shifts", "StepTemplates": "steps", "CostAccounts": "cost-accounts", "FundingDictionary": "funding", "ResourceCurves": "curves",
    "ExpenseReport": "report-cost", "Schedule": "schedule", "CheckSchedule": "check-schedule", "ProjectChecker": "project-checker", "LevelResources": "level",
    "GlobalChange": "global-change", "GlobalChangeFile": "global-change-spec", "GlobalChangeRules": "global-change-rules", "Reflections": "reflection",
    "ApplyActuals": "apply-actuals", "UpdateProgress": "update-progress", "StatusUpdates": "update-progress",
    "Timesheets": "usage-spreadsheet", "Summarize": "summarize", "TopDown": "top-down",
    "RecalculateAssignmentCosts": "recalc-costs", "IssueNavigator": "issue-navigator", "MonitorThresholds": "threshold-monitor",
    "ScheduleComparison": "schedule-compare", "JobServices": "jobs", "Reports": "reports", "Website": "publish-web",
    "AdminPreferences": "admin-preferences", "AdminCategories": "admin-categories", "WbsCategory": "admin-categories",
    "FinancialPeriodCalendars": "calendar-financial", "Currencies": "currencies", "UnitsOfMeasure": "units",
    "ManageAccounts": "accounts", "GlobalSecurity": "security", "ExchangeTemplates": "exchange-templates", "ProjectAccess": "project-access",
    "DatabaseConnectionSettings": "db-settings", "EppmConnections": "db-settings", "OpenCompatDatabase": "db-open", "ProjectCopyDelete": "project-copy", "WorkOffline": "offline",
    "RevisionHistory": "history", "HelpContents": "help-local", "WhatsNew": "whats-new", "OnlineHelp": "help-online", "About": "about",
    "OpenSelectedProject": "project-open", "MergeDeleteWbs": "wbs-merge", "WbsEarnedValue": "earned-value", "RelationshipLines": "relationship-lines",
}
CMD_ARG_ICON = {
    "Go(Pane::Projects": "projects", "Go(Pane::Activities": "activities", "Go(Pane::Wbs": "wbs", "Go(Pane::Resources": "resources",
    "Finance(0)": "calendar-financial", "CurtainsShown(true)": "curtain", "CurtainsShown(false)": "curtain", "Finance(1)": "funding-project", "Finance(2)": "budget",
    "UsageProfile(true)": "usage-profile-activity", "UsageProfile(false)": "usage-profile-resource",
    "ChartArrange(0)": "arrange-h", "ChartArrange(1)": "arrange-v", "ChartArrange(2)": "arrange",
    "ChartAlign(0)": "align-left", "ChartAlign(1)": "align-center", "ChartAlign(2)": "align-right", "ChartAlign(3)": "align",
    "ChartTemplate(255)": "chart-box",
    "WbsMove(sam_domain::wbs::Move::Up)": "move-up", "WbsMove(sam_domain::wbs::Move::Down)": "move-down", "WbsMove(sam_domain::wbs::Move::Left)": "move-left",
    "WbsMove(sam_domain::wbs::Move::Right)": "move-right", "WbsMove(sam_domain::wbs::Move::First)": "move-first", "WbsMove(sam_domain::wbs::Move::Last)": "move-last",
}
SCHEDULE_VIEWS = ["cs-relationship-type", "cs-logic", "cs-negative-lag", "cs-positive-lag", "cs-long-lag", "cs-hard-constraint", "cs-soft-constraint",
                  "cs-large-float", "cs-negative-float", "cs-large-duration", "cs-progress-before-dd", "cs-progress-after-dd", "cs-no-resources-cost",
                  "cs-late", "cs-missing-baseline", "cs-dangling-start", "cs-dangling-finish"]
# One command, several captions with their own meaning (the standard behaviour draws a different button for each).
CAPTION_ICON = {
    ("Print", "Print Preview"): "print-preview", ("Print", "Page Setup..."): "page-setup", ("Print", "Print"): "print", ("Print", "Print..."): "print",
    ("GanttOptions", "Bars"): "bars", ("GanttOptions", "Bars..."): "bars", ("GanttOptions", "Time Scale"): "timescale", ("GanttOptions", "Time Scale..."): "timescale",
    ("GanttOptions", "Curtain..."): "curtain", ("GanttOptions", "Add Curtain"): "curtain",
    ("Layouts", "Open..."): "layout-open", ("Layouts", "Columns"): "columns", ("Layouts", "Columns..."): "columns", ("Layouts", "Filter By"): "filter",
    ("Layouts", "Filters..."): "filter", ("Layouts", "Group and Sort by"): "group-sort", ("Layouts", "Group and Sort..."): "group-sort",
    ("Layouts", "Table Font and Row..."): "table-font",
}
CUSTOMIZE_BY_PLACE = {"View > Columns": "columns", "View > Filter By": "filter", "View > Group and Sort by": "group-sort", "View > Chart Box Template": "chart-customize"}
CHOICE_ITEMS = ("RecentProject(", "ToggleToolbar(", "ProjectsFilter(", "ProjectsGroup(", "ChartTemplate(0)", "ChartTemplate(1)", "ChartTemplate(2)", "ChartTemplate(3)")

def icon_for(row):
    cmd = row["cmd"].replace("Cmd::", "")
    caption = row["caption"].lstrip("▦≡⊞▣←→▱×◐▭▤$#▧↶−+ ").strip()
    if any(cmd.startswith(c) for c in CHOICE_ITEMS):
        return None
    if cmd.startswith("ScheduleView("):
        return SCHEDULE_VIEWS[int(cmd[13:-1])]
    base = cmd.split("(")[0]
    if (base, caption) in CAPTION_ICON:
        return CAPTION_ICON[(base, caption)]
    if base == "Layouts" and caption == "Customize...":
        return CUSTOMIZE_BY_PLACE.get(row.get("place", ""), "layout")
    if base == "Layouts":
        return "layout"
    for k, v in CMD_ARG_ICON.items():
        if cmd.startswith(k):
            return v
    return CMD_ICON[base]

# ---------------------------------------------------------------- SVG output
def svg_shape(s, theme):
    fill = color(theme, s.get("fill")) if s["t"] != "line" else "none"
    stroke = color(theme, s.get("stroke"))
    attrs = f'fill="{fill}"'
    if stroke != "none":
        attrs += f' stroke="{stroke}" stroke-width="{s["sw"]}" stroke-linecap="round" stroke-linejoin="round"'
        if s.get("dash"):
            attrs += f' stroke-dasharray="{" ".join(str(d) for d in s["dash"])}"'
    t = s["t"]
    if t == "rect":
        return f'<rect x="{s["x"]}" y="{s["y"]}" width="{s["w"]}" height="{s["h"]}" rx="{min(s["r"], s["w"] / 2, s["h"] / 2)}" {attrs}/>'
    if t == "circle":
        return f'<circle cx="{s["cx"]:.3f}" cy="{s["cy"]:.3f}" r="{s["r"]}" {attrs}/>'
    if t == "ellipse":
        return f'<ellipse cx="{s["cx"]}" cy="{s["cy"]}" rx="{s["rx"]}" ry="{s["ry"]}" {attrs}/>'
    pts = " ".join(f"{x},{y}" for x, y in s["pts"])
    if t == "poly":
        return f'<polygon points="{pts}" {attrs}/>'
    return f'<polyline points="{pts}" {attrs}/>'

def svg_defs(shapes, theme):
    """Top-lit gradients (objectBoundingBox, so each face is lit from its own top) for the families the shapes use."""
    fams = sorted({s["fill"].split(".")[0] for s in shapes if s["t"] != "line" and (s.get("fill") or "").endswith(".grad")})
    vgs = sorted({s["fill"] for s in shapes if s["t"] != "line" and (s.get("fill") or "").startswith("vg:")})
    if theme.startswith("disabled"):
        fams = []
    if not fams and not vgs:
        return ""
    vdefs = ""
    for v in vgs:
        _, top, bottom, at = v.split(":")
        vdefs += (f'<linearGradient id="{v[3:].replace("#", "").replace(":", "-")}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{top}"/>'
                  f'<stop offset="{int(at) / 100:g}" stop-color="{bottom}"/><stop offset="1" stop-color="{bottom}"/></linearGradient>')
    return "<defs>" + vdefs + "".join(
        f'<linearGradient id="g-{f}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{PALETTE[theme][f]["top"]}"/>'
        f'<stop offset="0.55" stop-color="{PALETTE[theme][f]["fill"]}"/><stop offset="1" stop-color="{PALETTE[theme][f]["fill"]}"/></linearGradient>' for f in fams) + "</defs>"

def svg(shapes, theme, size=24):
    body = svg_defs(shapes, theme) + "".join(svg_shape(s, theme) for s in shapes)
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 24 24">{body}</svg>'

def main():
    inv_path, out = sys.argv[1], sys.argv[2]
    rows = json.load(open(inv_path, encoding="utf-8"))
    for theme in ("light", "dark", "disabled", "disabled-dark"):
        os.makedirs(os.path.join(out, "svg", theme), exist_ok=True)
        for name, ic in ICONS.items():
            open(os.path.join(out, "svg", theme, name + ".svg"), "w", encoding="utf-8").write(svg(ic["shapes"], theme))
    os.makedirs(os.path.join(out, "app"), exist_ok=True)
    open(os.path.join(out, "app", "sam-scheduler.svg"), "w", encoding="utf-8").write(svg(app_mark(False), "light", 256))
    open(os.path.join(out, "app", "sam-scheduler-small.svg"), "w", encoding="utf-8").write(svg(app_mark(True), "light", 24))
    mapped, unused = [], set(ICONS)
    for r in rows:
        ic = icon_for(r)
        mapped.append({**r, "icon": ic})
        unused.discard(ic)
    json.dump(mapped, open(os.path.join(out, "command-icons.json"), "w", encoding="utf-8"), indent=1, ensure_ascii=False)
    json.dump({"grid": 24, "palette": PALETTE, "icons": ICONS, "app": {"large": app_mark(False), "small": app_mark(True)}},
              open(os.path.join(out, "icons.json"), "w", encoding="utf-8"))
    with_icon = [m for m in mapped if m["icon"]]
    print(f"icons {len(ICONS)}; inventory rows {len(mapped)}: {len(with_icon)} with an icon, {len(mapped) - len(with_icon)} choice/toggle items with a check mark")
    print("distinct commands with an icon:", len({m['cmd'] for m in with_icon}), "of", len({m['cmd'] for m in mapped}))
    print("icons not used by a command (row types and spares):", sorted(unused))

if __name__ == "__main__":
    main()
