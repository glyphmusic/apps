"""Builds the test app icons from the real ones: Android (src/preview, from
src/main) and desktop (assets/icons/test, from assets/icons).

Each icon gets a dark blue background with fine grid lines (like a blueprint),
so the test app is easy to tell apart from the real one. The note keeps its
own accent colour; the default icon uses amber.

    python scripts/make-test-icons.py
"""
from collections import Counter
from pathlib import Path
from PIL import Image, ImageChops, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent / "mobile/android/app/src"
SRC, DST = ROOT / "main/res/mipmap-xxxhdpi", ROOT / "preview/res/mipmap-xxxhdpi"
S = 512  # draw at 2x, save at the source size
BG, LINE, LINE_BOLD = (16, 38, 74), (40, 72, 120), (70, 108, 160)
DEFAULT_ACCENT = (255, 176, 46)


def grid():
    bg = Image.new("RGB", (S, S), BG)
    d = ImageDraw.Draw(bg)
    for k in range(0, S, 32):
        d.line([(k, 0), (k, S)], fill=LINE, width=2)
        d.line([(0, k), (S, k)], fill=LINE, width=2)
    for k in range(0, S, 128):
        d.line([(k, 0), (k, S)], fill=LINE_BOLD, width=3)
        d.line([(0, k), (S, k)], fill=LINE_BOLD, width=3)
    return bg.convert("RGBA")


def build(path: Path, accent=None, dst: Path = DST):
    src = Image.open(path).convert("RGBA")
    size = src.size
    base = src.resize((S, S), Image.LANCZOS)
    shape = base.getchannel("A")
    white, acc = Image.new("L", (S, S)), Image.new("L", (S, S))
    wp, ap, px = white.load(), acc.load(), base.load()
    colours = Counter()
    for y in range(S):
        for x in range(S):
            r, g, b, a = px[x, y]
            if a < 10:
                continue
            sat = max(r, g, b) - min(r, g, b)
            if sat > 40:
                ap[x, y] = min(255, int(sat * 1.6))
                if sat > 120:
                    colours[(r, g, b)] += 1
            else:
                wp[x, y] = max(0, min(255, int(((r + g + b) / 3 - 10) * 1.1)))
    accent = accent or (colours.most_common(1)[0][0] if colours else (255, 255, 255))
    halo = ImageChops.lighter(white, acc).filter(ImageFilter.MaxFilter(9)).filter(ImageFilter.GaussianBlur(3))
    im = grid()
    for colour, mask in ((BG, halo.point(lambda v: int(v * 0.85))), ((255, 255, 255), white), (accent, acc)):
        layer = Image.new("RGBA", (S, S), colour + (0,))
        layer.putalpha(mask)
        im = Image.alpha_composite(im, layer)
    im.putalpha(ImageChops.multiply(im.getchannel("A"), shape))
    im.resize(size, Image.LANCZOS).save(dst / path.name)


DST.mkdir(parents=True, exist_ok=True)
for p in sorted(SRC.glob("ic_launcher*.png")):
    build(p, DEFAULT_ACCENT if p.name == "ic_launcher.png" else None)
    print("made", p.name)

# Desktop "Glyph Test" (scripts/build-desktop-test.ps1): PNGs plus a .ico.
ICONS = ROOT.parent.parent.parent.parent / "assets/icons"
TEST = ICONS / "test"
TEST.mkdir(parents=True, exist_ok=True)
for n in (16, 32, 48, 64, 128, 256, 512):
    build(ICONS / f"icon-{n}.png", DEFAULT_ACCENT, TEST)
Image.open(TEST / "icon-256.png").save(TEST / "glyph.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
print("made desktop icons in", TEST)
