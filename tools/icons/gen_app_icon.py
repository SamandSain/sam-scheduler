"""Write the app icon's build inputs from packaging/windows/sam-scheduler.ico (the approved Sam Scheduler mark).

  python -I tools/icons/gen_app_icon.py

  packaging/windows/sam-scheduler.res      a Windows resource (one icon group, one icon per size) that the MSVC linker
                                           embeds in sam-desktop.exe (apps/desktop/build.rs): Explorer, Start, taskbar pins
  packaging/windows/sam-scheduler-64.rgba  64x64 RGBA pixels for the window and taskbar icon (apps/desktop/src/renderer.rs)

No crate is needed: link.exe takes .res files directly, and egui takes raw RGBA. Needs Pillow (PIL) to decode one PNG.
"""
import io
import os
import struct

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
WIN = os.path.join(REPO, "packaging", "windows")
ICO = os.path.join(WIN, "sam-scheduler.ico")

RT_ICON, RT_GROUP_ICON = 3, 14
LANG_EN_US = 0x0409


def read_ico(path):
    data = open(path, "rb").read()
    reserved, kind, count = struct.unpack_from("<HHH", data, 0)
    assert reserved == 0 and kind == 1, "not an icon file"
    images = []
    for i in range(count):
        w, h, colors, _, planes, bits, size, offset = struct.unpack_from("<BBBBHHII", data, 6 + 16 * i)
        images.append({"w": w, "h": h, "colors": colors, "planes": planes or 1, "bits": bits or 32, "blob": data[offset:offset + size]})
    return images


def resource(kind, name, blob, flags):
    """One RESOURCEHEADER (type and name as ordinals) and its data, DWORD aligned."""
    header = struct.pack("<II", len(blob), 32) + struct.pack("<HH", 0xFFFF, kind) + struct.pack("<HH", 0xFFFF, name)
    header += struct.pack("<IHHII", 0, flags, LANG_EN_US, 0, 0)
    assert len(header) == 32
    pad = (-len(blob)) % 4
    return header + blob + b"\0" * pad


def build_res(images):
    out = bytearray(resource(0, 0, b"", 0))  # the empty first entry every .res file starts with
    for n, im in enumerate(images, 1):
        out += resource(RT_ICON, n, im["blob"], 0x1010)
    group = struct.pack("<HHH", 0, 1, len(images))
    for n, im in enumerate(images, 1):
        group += struct.pack("<BBBBHHIH", im["w"], im["h"], im["colors"], 0, im["planes"], im["bits"], len(im["blob"]), n)
    out += resource(RT_GROUP_ICON, 1, group, 0x1030)
    return bytes(out)


def check_res(res, count):
    """Parse the file back: the empty entry, `count` icons, one group naming each icon once."""
    at, seen = 0, []
    while at < len(res):
        size, header = struct.unpack_from("<II", res, at)
        _, kind, _, name = struct.unpack_from("<HHHH", res, at + 8)
        seen.append((kind, name, size))
        at += header + size + ((-size) % 4)
    assert at == len(res) and seen[0] == (0, 0, 0)
    assert [k for k, _, _ in seen[1:]] == [RT_ICON] * count + [RT_GROUP_ICON], seen


def main():
    images = read_ico(ICO)
    res = build_res(images)
    check_res(res, len(images))
    open(os.path.join(WIN, "sam-scheduler.res"), "wb").write(res)
    from PIL import Image
    frame = next(im for im in images if im["w"] == 64)
    rgba = Image.open(io.BytesIO(frame["blob"])).convert("RGBA")
    assert rgba.size == (64, 64)
    open(os.path.join(WIN, "sam-scheduler-64.rgba"), "wb").write(rgba.tobytes())
    print("wrote sam-scheduler.res", len(res), "bytes,", len(images), "sizes:", sorted({im['w'] or 256 for im in images}), "and sam-scheduler-64.rgba")


if __name__ == "__main__":
    main()
