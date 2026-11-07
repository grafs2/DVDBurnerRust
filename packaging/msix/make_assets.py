"""Derive MSIX logo assets from the app icon (256x256 RGBA)."""
import sys
from pathlib import Path

from PIL import Image

src, out = Path(sys.argv[1]), Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)
icon = Image.open(src).convert('RGBA')


def square(size, pad=0.0):
    canvas = Image.new('RGBA', (size, size), (0, 0, 0, 0))
    inner = round(size * (1 - 2 * pad))
    im = icon.resize((inner, inner), Image.LANCZOS)
    canvas.paste(im, ((size - inner) // 2, (size - inner) // 2), im)
    return canvas


def wide(w, h, pad=0.1):
    canvas = Image.new('RGBA', (w, h), (0, 0, 0, 0))
    inner = round(h * (1 - 2 * pad))
    im = icon.resize((inner, inner), Image.LANCZOS)
    canvas.paste(im, ((w - inner) // 2, (h - inner) // 2), im)
    return canvas


files = {
    'StoreLogo.png': square(50),
    'Square44x44Logo.png': square(44),
    'Square44x44Logo.targetsize-24_altform-unplated.png': square(24),
    'Square44x44Logo.targetsize-32_altform-unplated.png': square(32),
    'Square44x44Logo.targetsize-48_altform-unplated.png': square(48),
    'Square44x44Logo.targetsize-256_altform-unplated.png': square(256),
    'Square150x150Logo.png': square(150, 0.12),
    'Wide310x150Logo.png': wide(310, 150),
    'Square310x310Logo.png': square(310, 0.12),
}
for name, im in files.items():
    im.save(out / name)
    print(name, im.size)
