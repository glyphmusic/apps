"""Turns Glyph's UI icons (assets/icons/ui/*.svg) into Android vector drawables
for the watch app (mobile/glyph-wear). Run: python scripts/wear_icons.py
Handles the shapes the icon set uses: path, rect (with rx), circle."""
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "assets" / "icons" / "ui"
OUT = ROOT / "mobile" / "glyph-wear" / "app" / "src" / "main" / "res" / "drawable"

ICONS = [
    "play", "pause", "skip-forward", "skip-back", "volume-2", "volume-x", "smartphone",
    "laptop", "monitor", "log-out", "circle-alert", "refresh-cw", "settings", "music-2",
    "wifi-off", "user-round", "minus", "plus", "chevron-left", "check", "external-link", "info",
]


def num(v: str) -> float:
    return float(v)


def rect_path(e) -> str:
    x, y = num(e.get("x", "0")), num(e.get("y", "0"))
    w, h = num(e.get("width")), num(e.get("height"))
    r = min(num(e.get("rx", e.get("ry", "0"))), w / 2, h / 2)
    if r == 0:
        return f"M{x},{y}h{w}v{h}h{-w}Z"
    return (f"M{x + r},{y}H{x + w - r}A{r},{r} 0 0 1 {x + w},{y + r}V{y + h - r}"
            f"A{r},{r} 0 0 1 {x + w - r},{y + h}H{x + r}A{r},{r} 0 0 1 {x},{y + h - r}"
            f"V{y + r}A{r},{r} 0 0 1 {x + r},{y}Z")


def circle_path(e) -> str:
    cx, cy, r = num(e.get("cx")), num(e.get("cy")), num(e.get("r"))
    return f"M{cx - r},{cy}A{r},{r} 0 1 0 {cx + r},{cy}A{r},{r} 0 1 0 {cx - r},{cy}Z"


def convert(name: str) -> str:
    text = (SRC / f"{name}.svg").read_text(encoding="utf-8")
    text = re.sub(r"<!--.*?-->", "", text, flags=re.S)
    root = ET.fromstring(text)
    ns = "{http://www.w3.org/2000/svg}"
    sw = root.get("stroke-width", "2")
    parts = []
    for e in root.iter():
        tag = e.tag.replace(ns, "")
        if tag == "path":
            d = e.get("d")
        elif tag == "rect":
            d = rect_path(e)
        elif tag == "circle":
            d = circle_path(e)
        else:
            continue
        filled = e.get("fill") == "currentColor"
        stroked = e.get("stroke") != "none"
        attrs = [f'android:pathData="{d}"']
        if filled:
            attrs.append('android:fillColor="#FFFFFFFF"')
        if stroked:
            attrs += ['android:strokeColor="#FFFFFFFF"', f'android:strokeWidth="{sw}"',
                      'android:strokeLineCap="round"', 'android:strokeLineJoin="round"']
        parts.append("    <path " + "\n        ".join(attrs) + " />")
    body = "\n".join(parts)
    return ('<?xml version="1.0" encoding="utf-8"?>\n'
            f"<!-- Generated from assets/icons/ui/{name}.svg by scripts/wear_icons.py -->\n"
            '<vector xmlns:android="http://schemas.android.com/apk/res/android"\n'
            '    android:width="24dp" android:height="24dp"\n'
            '    android:viewportWidth="24" android:viewportHeight="24">\n'
            f"{body}\n</vector>\n")


def main() -> int:
    OUT.mkdir(parents=True, exist_ok=True)
    for name in ICONS:
        (OUT / f"ic_{name.replace('-', '_')}.xml").write_text(convert(name), encoding="utf-8")
    print(f"{len(ICONS)} icons -> {OUT}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
