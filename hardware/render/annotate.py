"""Finish the renders: put each transparent PNG from render.py on a plain background and, where render.py
wrote a <view>.json, label the parts with leader lines. Writes docs/images/<view>.png.

  python hardware/render/annotate.py

Needs Pillow.
"""
import json
import math
import pathlib

from PIL import Image, ImageDraw, ImageFont

HERE = pathlib.Path(__file__).resolve().parent
RAW = HERE / "build" / "images"
OUT = HERE.parents[1] / "docs" / "images"
BACKGROUND = (244, 245, 247)
INK = (38, 42, 48)
ACCENT = (240, 140, 40)


def font(size):
    for name in ("segoeuisb.ttf", "seguisb.ttf", "segoeui.ttf", "arial.ttf", "DejaVuSans.ttf"):
        try:
            return ImageFont.truetype(name, size)
        except OSError:
            continue
    return ImageFont.load_default()


def leader_end(it, b):
    """Where the leader from the anchor meets the label box."""
    bx = b[0] if it["x"] < b[0] else b[2] if it["x"] > b[2] else (b[0] + b[2]) / 2
    return bx, (b[1] + b[3]) / 2


def crosses(it, b, box):
    """True if the leader from it to its box b passes through box (sampled along the line)."""
    ex, ey = leader_end(it, b)
    for k in range(1, 60):
        t = k / 60
        x, y = it["x"] + t * (ex - it["x"]), it["y"] + t * (ey - it["y"])
        if box[0] - 4 < x < box[2] + 4 and box[1] - 4 < y < box[3] + 4:
            return True
    return False


def place_labels(img, items, f):
    """Put each label out from the parts' middle along its anchor's direction, then push it down until it
    clears the labels already placed and no leader runs through another label. Returns (item, box) pairs."""
    w, h = img.size
    cx = sum(i["x"] for i in items) / len(items)
    cy = sum(i["y"] for i in items) / len(items)
    d = ImageDraw.Draw(img)
    placed = []
    for it in sorted(items, key=lambda i: i["y"]):
        tb = d.textbbox((0, 0), it["label"], font=f)
        tw, th = tb[2], tb[3]   # from the text origin, so the box holds the descenders too
        ang = math.atan2(it["y"] - cy, it["x"] - cx)
        r = 0.16 * w
        x = it["x"] + r * math.cos(ang)
        y = it["y"] + 0.6 * r * math.sin(ang)
        x = x - tw - 24 if math.cos(ang) < 0 else x
        x = min(max(x, 20), w - tw - 44)
        y = min(max(y, 20), h - th - 36)
        box = [x, y, x + tw + 24, y + th + 16]
        for _ in range(80):   # nudge down until it clears the labels and leaders already placed
            hit = next((b for _, b in placed if not (box[2] < b[0] - 8 or box[0] > b[2] + 8 or
                                                     box[3] < b[1] - 6 or box[1] > b[3] + 6)), None)
            if hit:
                dy = hit[3] + 8 - box[1]
            elif any(crosses(it, box, b) or crosses(p, b, box) for p, b in placed):
                dy = 12
            else:
                break
            box = [box[0], box[1] + dy, box[2], box[3] + dy]
        placed.append((it, box))
    return placed


def annotate(img, items):
    f = font(max(22, img.size[0] // 64))
    d = ImageDraw.Draw(img)
    placed = place_labels(img, items, f)
    for it, b in placed:   # leaders first, so the labels sit on top of them
        bx, by = leader_end(it, b)
        d.line([(it["x"], it["y"]), (bx, by)], fill=INK, width=3)
        d.ellipse([it["x"] - 7, it["y"] - 7, it["x"] + 7, it["y"] + 7], fill=ACCENT, outline=INK, width=2)
    for it, b in placed:
        d.rounded_rectangle(b, radius=10, fill=(255, 255, 255), outline=INK, width=2)
        d.text((b[0] + 12, b[1] + 6), it["label"], font=f, fill=INK)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for png in sorted(RAW.glob("*.png")):
        rgba = Image.open(png).convert("RGBA")
        img = Image.new("RGBA", rgba.size, BACKGROUND + (255,))
        img.alpha_composite(rgba)
        img = img.convert("RGB")
        meta = png.with_suffix(".json")
        if meta.exists():
            annotate(img, json.loads(meta.read_text()))
        img.save(OUT / png.name, optimize=True)
        print(f"wrote docs/images/{png.name}")


if __name__ == "__main__":
    main()
