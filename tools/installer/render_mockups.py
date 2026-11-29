"""Mock-ups of SAM Scheduler's setup wizard and Database Configuration.

    python -I tools/installer/render_mockups.py OUT_DIR

The installer pages are drawn from packaging/wix/SamUI.wxs and the feature tree of packaging/wix/Sam.wxs (the same
coordinates, texts, fonts and artwork the .msi uses), at twice the real size. The Database Configuration and sign-in
screens follow apps/desktop/src/database_configuration_ui.rs and login_ui.rs in the egui look (theme.rs tokens).
These are pictures for review, not screenshots: Windows draws the real buttons and boxes itself.
"""
from __future__ import annotations

import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

from PIL import Image, ImageDraw

sys.path.insert(0, str(Path(__file__).resolve().parent))
import installer_art as art  # noqa: E402

REPO = Path(__file__).resolve().parents[2]
NS = {"w": "http://wixtoolset.org/schemas/v4/wxs"}
SCALE = 2.0
DLU = 493 / 370 * SCALE  # px per dialog unit at this scale
PT = 96 / 72 * SCALE     # px per point
VARS = {"ProductName": "SAM Scheduler", "ProductVersion": "0.2.0", "INSTALLFOLDER": r"C:\Program Files\SAM Scheduler" + "\\"}

# ---------- a small MSI condition evaluator (NOT, AND, OR, =, <>, ~=, parentheses, properties) ----------
TOKEN = re.compile(r'\s*(\(|\)|<>|~=|=|"[^"]*"|[A-Za-z_][A-Za-z0-9_.]*|\d+)')


def evaluate(cond: str | None, props: dict) -> bool:
    if not cond:
        return True
    tokens = [t for t in TOKEN.findall(cond)]
    pos = 0

    def peek():
        return tokens[pos] if pos < len(tokens) else None

    def take():
        nonlocal pos
        pos += 1
        return tokens[pos - 1]

    def value(tok):
        if tok.startswith('"'):
            return tok[1:-1]
        if tok.isdigit():
            return tok
        v = props.get(tok)
        return "" if v in (None, False) else ("1" if v is True else str(v))

    def atom():
        tok = take()
        if tok == "(":
            v = expr()
            take()
            return v
        if tok.upper() == "NOT":
            return not atom()
        left = value(tok)
        if peek() in ("=", "<>", "~="):
            op = take()
            right = value(take())
            if op == "=":
                return left == right
            if op == "~=":
                return left.lower() == right.lower()
            return left != right
        return left not in ("", "0")

    def conj():
        v = atom()
        while peek() and peek().upper() == "AND":
            take()
            v = atom() and v
        return v

    def expr():
        v = conj()
        while peek() and peek().upper() == "OR":
            take()
            v = conj() or v
        return v

    return expr()


# ---------- drawing helpers ----------
def styles(root) -> dict:
    out = {}
    for ts in root.iter("{%s}TextStyle" % NS["w"]):
        face = ts.get("FaceName")
        weight = "semibold" if "Semibold" in face else ("bold" if ts.get("Bold") == "yes" else "regular")
        color = (int(ts.get("Red", 0)), int(ts.get("Green", 0)), int(ts.get("Blue", 0)))
        out[ts.get("Id")] = (art.font(int(round(float(ts.get("Size")) * PT)), weight), color)
    return out


def resolve(text: str, no_prefix: bool) -> str:
    text = re.sub(r"\[(\w+)\]", lambda m: VARS.get(m.group(1), m.group(0)), text)
    if not no_prefix:
        text = text.replace("&&", "\0").replace("&", "").replace("\0", "&")
    return text


def wrap(draw, text, fnt, width):
    lines = []
    for para in text.split("\n"):
        words, line = para.split(" "), ""
        for w in words:
            trial = (line + " " + w).strip()
            if draw.textlength(trial, font=fnt) <= width or not line:
                line = trial
            else:
                lines.append(line)
                line = w
        lines.append(line)
    return lines


def text_block(draw, xy, text, fnt, color, width, line_gap=1.18):
    x, y = xy
    asc, desc = fnt.getmetrics()
    for line in wrap(draw, text, fnt, width):
        draw.text((x, y), line, font=fnt, fill=color)
        y += (asc + desc) * line_gap
    return y


def button(draw, img, rect, label, default=False, disabled=False, shield=False, icon=None, primary=False, fnt=None):
    x0, y0, x1, y1 = rect
    fnt = fnt or art.font(int(9 * PT))
    if primary and not disabled:
        draw.rounded_rectangle(rect, radius=4, fill=art.BLUE, outline=art.BLUE_DEEP)
        color = art.WHITE
        fnt = art.font(int(9 * PT), "semibold")
    else:
        draw.rectangle(rect, fill=(225, 225, 225) if not disabled else (204, 204, 204), outline=(0, 120, 215) if default and not disabled else (173, 173, 173), width=2 if default and not disabled else 1)
        color = (160, 160, 160) if disabled else (0, 0, 0)
    if icon is not None:
        ic = icon.resize((int(16 * SCALE), int(16 * SCALE)))
        img.paste(ic, (int((x0 + x1 - ic.width) / 2), int((y0 + y1 - ic.height) / 2)), ic)
        return
    tw = draw.textlength(label, font=fnt)
    sx = 0
    if shield:
        sx = 14 * SCALE
    tx = (x0 + x1 - tw - sx) / 2 + sx
    asc, desc = fnt.getmetrics()
    ty = (y0 + y1 - asc - desc) / 2
    if shield:
        sh = [(tx - sx, ty + 3 * SCALE), (tx - sx + 5 * SCALE, ty + 1 * SCALE), (tx - sx + 10 * SCALE, ty + 3 * SCALE),
              (tx - sx + 10 * SCALE, ty + 8 * SCALE), (tx - sx + 5 * SCALE, ty + 13 * SCALE), (tx - sx, ty + 8 * SCALE)]
        draw.polygon(sh, fill=(0, 102, 204))
        draw.polygon(sh[:3] + [(tx - sx + 5 * SCALE, ty + 8 * SCALE)], fill=(255, 196, 0))
    draw.text((tx, ty), label, font=fnt, fill=color)


def sunken(draw, rect, fill=(255, 255, 255)):
    draw.rectangle(rect, fill=fill, outline=(122, 122, 122))


def feature_tree(wxs: Path):
    root = ET.parse(wxs).getroot()
    rows = []

    def walk(el, depth):
        for f in el.findall("w:Feature", NS):
            rows.append((depth, f.get("Title"), f.get("Level") == "1", bool(f.findall("w:Feature", NS))))
            walk(f, depth + 1)

    walk(root.find("w:Package", NS), 0)
    return rows


def window(title: str, w: int, h: int, client: Image.Image) -> Image.Image:
    bar = int(31 * SCALE)
    out = Image.new("RGB", (w + 2, h + bar + 1), (255, 255, 255))
    d = ImageDraw.Draw(out)
    d.rectangle([0, 0, w + 1, h + bar], outline=(24, 131, 215))
    art.draw_mark(out, 8 * SCALE, 7 * SCALE, 16 * SCALE)
    d.text((32 * SCALE, 7 * SCALE), title, font=art.font(int(9 * PT)), fill=(0, 0, 0))
    cx = w - 23 * SCALE
    d.line([(cx - 5 * SCALE, 10 * SCALE), (cx + 5 * SCALE, 20 * SCALE)], fill=(0, 0, 0), width=2)
    d.line([(cx + 5 * SCALE, 10 * SCALE), (cx - 5 * SCALE, 20 * SCALE)], fill=(0, 0, 0), width=2)
    out.paste(client, (1, bar))
    return out


# ---------- installer pages from SamUI.wxs ----------
def render_dialog(root, dialog_id: str, props: dict, extras: dict | None = None) -> Image.Image:
    extras = extras or {}
    st = styles(root)
    normal_font, normal_color = st["Sam_Font_Normal"]
    dlg = next(d for d in root.iter("{%s}Dialog" % NS["w"]) if d.get("Id") == dialog_id)
    W, H = int(int(dlg.get("Width")) * DLU), int(int(dlg.get("Height")) * DLU)
    img = Image.new("RGB", (W, H), (240, 240, 240))
    d = ImageDraw.Draw(img)
    art_dir = REPO / "packaging" / "wix" / "art"
    binaries = {"SamDialogBmp": "SamDialog.bmp", "SamBannerBmp": "SamBanner.bmp", "SamInfoIco": "SamInfo.ico",
                "SamExclamIco": "SamExclam.ico", "SamUpIco": "SamUp.ico", "SamNewIco": "SamNew.ico"}
    for c in dlg.findall("w:Control", NS):
        hidden = c.get("Hidden") == "yes"
        if c.get("ShowCondition"):
            hidden = not evaluate(c.get("ShowCondition"), props)
        if c.get("HideCondition") and evaluate(c.get("HideCondition"), props):
            hidden = True
        if hidden:
            continue
        x, y = int(c.get("X")) * DLU, int(c.get("Y")) * DLU
        w, h = int(c.get("Width")) * DLU, int(c.get("Height")) * DLU
        rect = (x, y, x + w, y + h)
        kind, text = c.get("Type"), c.get("Text") or ""
        disabled = c.get("Disabled") == "yes" or (c.get("DisableCondition") and evaluate(c.get("DisableCondition"), props))
        if kind == "Bitmap":
            bmp = Image.open(art_dir / binaries[text]).convert("RGB").resize((int(w), int(h)), Image.LANCZOS)
            img.paste(bmp, (int(x), int(y)))
        elif kind == "Line":
            d.line([(x, y), (x + w, y)], fill=(160, 160, 160), width=1)
            d.line([(x, y + 1), (x + w, y + 1)], fill=(255, 255, 255), width=1)
        elif kind == "Text":
            fnt, color = normal_font, normal_color
            m = re.match(r"\{\\(\w+)\}", text)
            if m:
                fnt, color = st[m.group(1)]
                text = text[m.end():]
            text = extras.get(c.get("Id"), text)
            text_block(d, (x, y), resolve(text, c.get("NoPrefix") == "yes"), fnt, color, w)
        elif kind == "PushButton":
            icon = None
            if c.get("Icon") == "yes":
                icon = Image.open(art_dir / binaries[text]).convert("RGBA")
            button(d, img, rect, resolve(text, False), default=c.get("Default") == "yes", disabled=disabled,
                   shield=c.get("ElevationShield") == "yes", icon=icon)
        elif kind == "CheckBox":
            b = 13 * SCALE
            by = y + (h - b) / 2
            d.rectangle([x, by, x + b, by + b], fill=(255, 255, 255), outline=(51, 51, 51))
            if props.get(c.get("Property")):
                d.line([(x + 3 * SCALE, by + 7 * SCALE), (x + 5.5 * SCALE, by + 10 * SCALE), (x + 10.5 * SCALE, by + 3.5 * SCALE)], fill=(0, 0, 0), width=int(2 * SCALE))
            d.text((x + b + 5 * SCALE, by - 1 * SCALE), resolve(text, False), font=normal_font, fill=(0, 0, 0))
        elif kind == "RadioButtonGroup":
            group = c.find("w:RadioButtonGroup", NS)
            for rb in group.findall("w:RadioButton", NS):
                rx, ry = x + int(rb.get("X")) * DLU, y + int(rb.get("Y")) * DLU
                b = 12 * SCALE
                d.ellipse([rx, ry + 1 * SCALE, rx + b, ry + b + 1 * SCALE], fill=(255, 255, 255), outline=(51, 51, 51))
                if props.get(c.get("Property")) == rb.get("Value"):
                    d.ellipse([rx + 3.5 * SCALE, ry + 4.5 * SCALE, rx + b - 3.5 * SCALE, ry + b - 2.5 * SCALE], fill=(0, 0, 0))
                d.text((rx + b + 5 * SCALE, ry), resolve(rb.get("Text"), False), font=normal_font, fill=(0, 0, 0))
        elif kind == "GroupBox":
            d.rectangle(rect, outline=(220, 220, 220))
        elif kind == "SelectionTree":
            sunken(d, rect)
            tree = Image.new("RGB", (int(w) - 2, int(h) - 2), (255, 255, 255))
            td = ImageDraw.Draw(tree)
            yy = 3 * SCALE
            for depth, title, on, has_children in feature_tree(REPO / "packaging" / "wix" / "Sam.wxs"):
                xx = 4 * SCALE + depth * 14 * SCALE
                if has_children:
                    td.rectangle([xx, yy + 4 * SCALE, xx + 8 * SCALE, yy + 12 * SCALE], outline=(150, 150, 150))
                    td.line([(xx + 2 * SCALE, yy + 8 * SCALE), (xx + 6 * SCALE, yy + 8 * SCALE)], fill=(60, 60, 60), width=2)
                dx = xx + 11 * SCALE
                drive = (dx, yy + 3 * SCALE, dx + 14 * SCALE, yy + 12 * SCALE)
                td.rectangle(drive, fill=(200, 200, 200) if on else (255, 255, 255), outline=(90, 90, 90))
                if not on:
                    td.line([(drive[0], drive[1]), (drive[2], drive[3])], fill=(200, 40, 40), width=2)
                    td.line([(drive[0], drive[3]), (drive[2], drive[1])], fill=(200, 40, 40), width=2)
                sel = title == extras.get("selected")
                tx = dx + 18 * SCALE
                if sel:
                    td.rectangle([tx - 2, yy, tx + td.textlength(title, font=normal_font) + 2, yy + 15 * SCALE], fill=(0, 120, 215))
                td.text((tx, yy - 1 * SCALE), title, font=normal_font, fill=(255, 255, 255) if sel else (0, 0, 0))
                yy += 15.5 * SCALE
            img.paste(tree, (int(x) + 1, int(y) + 1))
        elif kind == "ProgressBar":
            sunken(d, rect, fill=(230, 230, 230))
            d.rectangle([x + 1, y + 1, x + w * 0.62, y + h - 1], fill=(6, 176, 37))
        elif kind in ("ListBox", "DirectoryList"):
            sunken(d, rect)
            for i, row in enumerate(extras.get(c.get("Id"), [])):
                d.text((x + 6 * SCALE, y + 4 * SCALE + i * 17 * SCALE), row, font=normal_font, fill=(0, 0, 0))
        elif kind == "VolumeCostList":
            sunken(d, rect)
            cols = ["Volume", "Disk Size", "Available", "Required", "Difference"]
            widths = [120, 70, 70, 70, 70]
            cx = x
            for col, cw in zip(cols, widths):
                d.rectangle([cx, y, cx + cw * DLU * 0.8, y + 18 * SCALE], fill=(245, 245, 245), outline=(210, 210, 210))
                d.text((cx + 4 * SCALE, y + 2 * SCALE), col, font=normal_font, fill=(0, 0, 0))
                cx += cw * DLU * 0.8
            row = ["C:", "237GB", "48GB", "214MB", "47GB"]
            cx = x
            for val, cw in zip(row, widths):
                d.text((cx + 4 * SCALE, y + 22 * SCALE), val, font=normal_font, fill=(0, 0, 0))
                cx += cw * DLU * 0.8
        elif kind in ("PathEdit", "DirectoryCombo", "Edit"):
            sunken(d, (x, y, x + w, y + min(h, 18 * DLU)))
            val = extras.get(c.get("Id"), VARS["INSTALLFOLDER"] if kind == "PathEdit" else "SAM Scheduler")
            d.text((x + 4 * SCALE, y + 3 * SCALE), val, font=normal_font, fill=(0, 0, 0))
            if kind == "DirectoryCombo":
                d.polygon([(x + w - 14 * SCALE, y + 9 * SCALE), (x + w - 6 * SCALE, y + 9 * SCALE), (x + w - 10 * SCALE, y + 14 * SCALE)], fill=(60, 60, 60))
        elif kind == "Icon":
            ic = Image.open(art_dir / binaries[text]).convert("RGBA").resize((int(w), int(h)), Image.LANCZOS)
            img.paste(ic, (int(x), int(y)), ic)
    title = resolve(dlg.get("Title"), True)
    return window(title, W, H, img)


INSTALLER_PAGES = [
    ("01-welcome", "WelcomeDlg", {}, {}),
    ("02-choose-setup-type", "InstallTypeDlg", {}, {}),
    ("03-advanced-setup", "CustomizeDlg", {"WixUI_InstallMode": "InstallCustom"},
     {"selected": "SAM Standalone (SQLite)", "ItemDescription": "Create or connect to a standalone database kept in one file on this computer.",
      "ItemSize": "This part needs 1KB on your hard drive."}),
    ("04-change-destination-folder", "BrowseDlg", {}, {"DirectoryList": ["drivers"]}),
    ("05-disk-usage", "DiskCostDlg", {}, {}),
    ("06-ready-to-install", "VerifyReadyDlg", {"WixUI_InstallMode": "InstallTypical"}, {}),
    ("07-installing", "ProgressDlg", {}, {"ActionText": "Copying new files: sam-desktop.exe"}),
    ("08-completed-next-steps", "ExitDialog", {"RUNDBCONFIG": "1"}, {}),
    ("09-maintenance-welcome", "MaintenanceWelcomeDlg", {"Installed": True}, {}),
    ("10-change-repair-remove", "MaintenanceTypeDlg", {"Installed": True}, {}),
    ("11-ready-to-remove", "VerifyReadyDlg", {"Installed": True, "WixUI_InstallMode": "Remove"}, {}),
    ("12-cancel-prompt", "CancelDlg", {}, {}),
    ("13-files-in-use", "MsiRMFilesInUse", {"WixUIRMOption": "UseRM"}, {"List": ["SAM Scheduler"]}),
    ("14-setup-stopped", "UserExit", {}, {}),
]


# ---------- egui screens (Database Configuration and sign-in) ----------
class Egui:
    """Draws one egui window in SAM's look: white window, Sam-blue semibold heading with the mark, labelled fields."""

    def __init__(self, title: str, width: int, height: int):
        self.s = SCALE
        self.img = Image.new("RGB", (int(width * self.s), int(height * self.s)), art.PANEL)
        self.d = ImageDraw.Draw(self.img)
        self.f = art.font(int(13.5 * self.s))
        self.fs = art.font(int(13.5 * self.s), "semibold")
        self.small = art.font(int(12 * self.s))
        m = 14 * self.s
        self.box = (m, m, self.img.width - m, self.img.height - m)
        self.d.rounded_rectangle(self.box, radius=6 * self.s, fill=art.WHITE, outline=(178, 201, 216), width=int(self.s))
        x0, y0 = self.box[0] + 16 * self.s, self.box[1] + 14 * self.s
        art.draw_mark(self.img, x0, y0, 22 * self.s)
        self.d.text((x0 + 30 * self.s, y0), title, font=art.font(int(15 * self.s * 1.07), "semibold"), fill=art.BLUE_DEEP)
        self.x0 = x0
        self.y = y0 + 34 * self.s
        self.d.line([(self.box[0] + 1, self.y), (self.box[2] - 1, self.y)], fill=art.BORDER, width=int(self.s))
        self.y += 12 * self.s
        self.label_w = 150 * self.s

    def text(self, s, color=None, font=None, gap=6):
        self.y = text_block(self.d, (self.x0, self.y), s, font or self.f, color or art.INK, self.box[2] - self.x0 - 16 * self.s) + gap * self.s

    def section(self, s):
        self.y += 4 * self.s
        self.d.text((self.x0, self.y), s, font=self.fs, fill=art.BLUE_DEEP)
        self.y += 24 * self.s

    def field(self, label, value="", password=False, hint="", width=260, browse=False, combo=False, indent=0):
        x = self.x0 + indent * self.s
        self.d.text((x, self.y + 3 * self.s), label, font=self.f, fill=art.INK)
        fx = x + self.label_w
        fw = width * self.s
        r = (fx, self.y, fx + fw, self.y + 24 * self.s)
        self.d.rounded_rectangle(r, radius=3 * self.s, fill=art.WHITE, outline=art.BORDER, width=int(self.s))
        shown = ("\u2022" * len(value)) if password else value
        self.d.text((fx + 6 * self.s, self.y + 3 * self.s), shown or hint, font=self.f, fill=art.INK if shown else (150, 160, 168))
        if combo:
            cx = fx + fw - 16 * self.s
            self.d.polygon([(cx, self.y + 10 * self.s), (cx + 9 * self.s, self.y + 10 * self.s), (cx + 4.5 * self.s, self.y + 15 * self.s)], fill=art.INK)
        if browse:
            self.btn("Browse...", fx + fw + 8 * self.s, self.y, 84)
        self.y += 32 * self.s

    def btn(self, label, x, y, w, primary=False, disabled=False, h=26):
        r = (x, y, x + w * self.s, y + h * self.s)
        if primary and not disabled:
            self.d.rounded_rectangle(r, radius=4 * self.s, fill=art.BLUE, outline=art.BLUE_DEEP)
            fnt, col = self.fs, art.WHITE
        else:
            self.d.rounded_rectangle(r, radius=4 * self.s, fill=(248, 250, 252) if not disabled else (240, 243, 245), outline=art.BORDER)
            fnt, col = self.f, (170, 178, 185) if disabled else art.INK
        tw = self.d.textlength(label, font=fnt)
        self.d.text(((r[0] + r[2] - tw) / 2, y + 4 * self.s), label, font=fnt, fill=col)
        return r[2]

    def check(self, label, on=True, indent=0):
        x = self.x0 + indent * self.s
        b = 15 * self.s
        self.d.rounded_rectangle([x, self.y + 3 * self.s, x + b, self.y + 3 * self.s + b], radius=3 * self.s, fill=art.BLUE if on else art.WHITE, outline=art.BLUE if on else art.BORDER)
        if on:
            self.d.line([(x + 3.5 * self.s, self.y + 11 * self.s), (x + 6.5 * self.s, self.y + 14 * self.s), (x + 12 * self.s, self.y + 6.5 * self.s)], fill=art.WHITE, width=int(2 * self.s))
        self.d.text((x + b + 8 * self.s, self.y + 1 * self.s), label, font=self.f, fill=art.INK)
        self.y += 28 * self.s

    def radio(self, label, on, indent=0):
        x = self.x0 + indent * self.s
        b = 15 * self.s
        self.d.ellipse([x, self.y + 3 * self.s, x + b, self.y + 3 * self.s + b], fill=art.WHITE, outline=art.BLUE if on else art.BORDER, width=int(1.5 * self.s))
        if on:
            self.d.ellipse([x + 4 * self.s, self.y + 7 * self.s, x + b - 4 * self.s, self.y + b - 1 * self.s], fill=art.BLUE)
        self.d.text((x + b + 8 * self.s, self.y + 1 * self.s), label, font=self.f, fill=art.INK)
        self.y += 28 * self.s

    def chip(self, label, ok=True):
        bg, fg = ((213, 239, 223), (29, 100, 64)) if ok else (art.COPPER_TINT if hasattr(art, "COPPER_TINT") else (251, 229, 208), (154, 90, 34))
        tw = self.d.textlength(label, font=self.small)
        r = (self.x0, self.y, self.x0 + tw + 20 * self.s, self.y + 24 * self.s)
        self.d.rounded_rectangle(r, radius=12 * self.s, fill=bg)
        self.d.text((self.x0 + 10 * self.s, self.y + 4 * self.s), label, font=self.small, fill=fg)
        self.y += 34 * self.s

    def table(self, header, rows, selected=0, height=150):
        x0, x1 = self.x0, self.box[2] - 16 * self.s
        widths = [0.22, 0.34, 0.44]
        self.d.rectangle([x0, self.y, x1, self.y + height * self.s], fill=art.WHITE, outline=art.BORDER)
        hx = x0
        self.d.rectangle([x0 + 1, self.y + 1, x1 - 1, self.y + 26 * self.s], fill=art.BLUE_TINT)
        for col, wv in zip(header, widths):
            self.d.text((hx + 8 * self.s, self.y + 4 * self.s), col, font=self.fs, fill=art.INK)
            hx += (x1 - x0) * wv
        yy = self.y + 28 * self.s
        for i, row in enumerate(rows):
            if i == selected:
                self.d.rectangle([x0 + 1, yy, x1 - 1, yy + 26 * self.s], fill=art.BLUE_SELECT if hasattr(art, "BLUE_SELECT") else (205, 227, 241))
                self.d.rectangle([x0 + 1, yy, x0 + 4 * self.s, yy + 26 * self.s], fill=art.BLUE)
            hx = x0
            for val, wv in zip(row, widths):
                self.d.text((hx + 8 * self.s, yy + 4 * self.s), val, font=self.f, fill=art.INK)
                hx += (x1 - x0) * wv
            yy += 26 * self.s
        self.y += (height + 10) * self.s

    def footer(self, buttons):
        """buttons: list of (label, width, primary, disabled), drawn right-aligned on the bottom row."""
        y = self.box[3] - 44 * self.s
        self.d.line([(self.box[0] + 1, y - 10 * self.s), (self.box[2] - 1, y - 10 * self.s)], fill=art.BORDER, width=int(self.s))
        x = self.box[2] - 16 * self.s
        for label, w, primary, disabled in reversed(buttons):
            x -= w * self.s
            self.btn(label, x, y, w, primary, disabled)
            x -= 8 * self.s

    def save(self, path):
        self.img.save(path)


def egui_pages(out: Path):
    W, H = 640, 560
    pages = []

    g = Egui("Sign in", 520, 330)
    g.field("Login Name", "admin", width=250)
    g.field("Password", "secretpw", password=True, width=250)
    g.field("Database", "PMDB", combo=True, width=250)
    g.btn("Database Configuration...", g.x0 + g.label_w, g.y - 2 * g.s, 250)
    g.y += 34 * g.s
    g.footer([("Connect", 100, True, False), ("Cancel", 90, False, False)])
    pages.append(("20-sign-in", g))

    g = Egui("Database Configuration", W, 430)
    g.text("Each alias names a database SAM Scheduler can open. Add one, or select one to modify it.", color=art.SECONDARY)
    g.table(["Alias", "Driver type", "Database"], [["PMDB", "SAM Standalone (SQLite)", r"...\Sam Scheduler\workspaces\sam-scheduler.db"],
                                                   ["COMPAT-SITE", "Microsoft SQL Server/SQL Express", "refserver,1433/PMDB"]], selected=0, height=140)
    x = g.x0
    x = g.btn("Add...", x, g.y, 90) + 8 * g.s
    x = g.btn("Modify...", x, g.y, 90) + 8 * g.s
    g.btn("Delete", x, g.y, 90)
    g.footer([("Close", 90, False, False)])
    pages.append(("21-database-configuration-aliases", g))

    g = Egui("Database Configuration: Select Driver Type", W, 420)
    g.field("Database Alias", "PMDB", width=300)
    g.field("Driver Type", "SAM Standalone (SQLite)", combo=True, width=300)
    g.y += 6 * g.s
    g.radio("Add a new standalone database and connection", True, indent=0)
    g.radio("Add a connection to an existing standalone database", False, indent=0)
    g.footer([("Back", 80, False, True), ("Next", 80, True, False), ("Cancel", 80, False, False)])
    pages.append(("22-select-driver-type-standalone", g))

    g = Egui("Database Configuration: New Standalone Database", W, 520)
    g.field("Login Name", "admin", width=300)
    g.field("Personal Name", "the owner", width=300)
    g.field("Enter new password", "secretpw", password=True, width=300)
    g.field("Confirm new password", "secretpw", password=True, width=300)
    g.section("Base Currency")
    g.field("Abbreviation", "USD", width=120, indent=12)
    g.field("Name", "US Dollar", width=300, indent=12)
    g.field("Symbol", "$", width=120, indent=12)
    g.footer([("Back", 80, False, False), ("Next", 80, True, False), ("Cancel", 80, False, False)])
    pages.append(("23-new-standalone-login-and-currency", g))

    g = Egui("Database Configuration: New Standalone Database", W, 400)
    g.field("File Name", r"C:\Users\Planner\Documents\SAMStandalone.db", width=330, browse=True)
    g.check("Load sample data", True)
    g.y += 6 * g.s
    g.chip("Test passed: the new database can be created here, and the entries are complete.")
    g.footer([("Back", 80, False, False), ("Test", 80, False, False), ("Save", 80, True, False), ("Cancel", 80, False, False)])
    pages.append(("24-new-standalone-file-test-save", g))

    g = Egui("Database Configuration: Existing Standalone Database", W, 360)
    g.field("File Name", r"C:\Users\Planner\Documents\SAMStandalone.db", width=330, browse=True)
    g.y += 6 * g.s
    g.chip("Test passed: SAM standalone database, 3 projects.")
    g.footer([("Back", 80, False, False), ("Test", 80, False, False), ("Save", 80, True, False), ("Cancel", 80, False, False)])
    pages.append(("25-existing-standalone-file", g))

    g = Egui("Database Configuration: Select Driver Type", W, 560)
    g.field("Database Alias", "COMPAT-SITE", width=300)
    g.field("Driver Type", "Microsoft SQL Server/SQL Express", combo=True, width=300)
    g.field("Connection String", "refserver.example.com,1433/PMDB", width=300)
    g.text("Server,port/database, or server\\instance/database for a named instance.", color=art.SECONDARY, font=g.small)
    g.check("Enable Project Checker", False)
    g.check("Enable SQL Logging", False)
    g.section("Keystore")
    g.check("Use default database keystore", True, indent=12)
    g.field("Keystore file", "", width=250, browse=True, indent=12, hint="Key file (optional)")
    g.field("Key Name", "", width=250, combo=True, indent=12)
    g.footer([("Back", 80, False, True), ("Next", 80, True, False), ("Cancel", 80, False, False)])
    pages.append(("26-select-driver-type-sql-server", g))

    g = Egui("Database Configuration: Select Driver Type", W, 470)
    g.field("Database Alias", "COMPAT-ORA", width=300)
    g.field("Driver Type", "the database", combo=True, width=300)
    g.field("the database Connection String", "//refdb.example.com:1521/PMDB", width=300)
    g.text("//server:listen port/service name (EZCONNECT), or the TNSNAMES database name.", color=art.SECONDARY, font=g.small)
    g.section("Keystore")
    g.check("Use default database keystore", True, indent=12)
    g.footer([("Back", 80, False, True), ("Next", 80, True, False), ("Cancel", 80, False, False)])
    pages.append(("27-select-driver-type-database", g))

    g = Egui("Database Configuration: Public Login", W, 420)
    g.section("Enter public login information")
    g.field("Public User Name", "pubuser", width=260)
    g.field("Public Password", "pubpass1", password=True, width=260)
    g.field("Public Group ID", "1", width=80)
    g.text("The password is kept sealed for your Windows account; it is never written as plain text.", color=art.SECONDARY, font=g.small)
    g.chip("Test passed: connected to PMDB on refserver.example.com; 42 projects.")
    g.footer([("Back", 80, False, False), ("Test", 80, False, False), ("Save", 80, True, False), ("Cancel", 80, False, False)])
    pages.append(("28-public-login-test-save", g))

    g = Egui("Database Configuration", W, 330)
    g.text("No database is set up yet. SAM Scheduler needs one before it can open as expected.", font=g.fs)
    g.text("Click Add to create a new standalone database or connect to an existing one.", color=art.SECONDARY)
    g.table(["Alias", "Driver type", "Database"], [], selected=-1, height=70)
    g.btn("Add...", g.x0, g.y, 90, primary=True)
    g.footer([("Close", 90, False, False)])
    pages.append(("29-first-run-no-database", g))

    for name, page in pages:
        page.save(out / f"{name}.png")
        yield out / f"{name}.png"


def main() -> int:
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else REPO / ".local" / "mockups"
    out.mkdir(parents=True, exist_ok=True)
    root = ET.parse(REPO / "packaging" / "wix" / "SamUI.wxs").getroot()
    art_dir = REPO / "packaging" / "wix" / "art"
    Image.open(art_dir / "SamDialog.bmp").save(out / "00-dialog-bitmap-493x312-real-size.png")
    Image.open(art_dir / "SamBanner.bmp").save(out / "00-banner-bitmap-493x58-real-size.png")
    for name, dialog, props, extras in INSTALLER_PAGES:
        render_dialog(root, dialog, props, extras).save(out / f"{name}.png")
        print(out / f"{name}.png")
    for path in egui_pages(out):
        print(path)
    return 0


if __name__ == "__main__":
    sys.exit(main())
