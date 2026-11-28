"""Procedural demo 'video frames' for the Store screenshots (no third-party imagery).

python packaging/store/make_scenes.py <outdir>
"""
import math, random, sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

def grad(w, h, stops):
    img = Image.new("RGB", (w, h))
    px = img.load()
    for y in range(h):
        t = y / (h - 1)
        for i in range(len(stops) - 1):
            (t0, c0), (t1, c1) = stops[i], stops[i + 1]
            if t0 <= t <= t1:
                f = (t - t0) / (t1 - t0)
                c = tuple(int(c0[k] + (c1[k] - c0[k]) * f) for k in range(3))
                break
        for x in range(w):
            px[x, y] = c
    return img

def mountains(d, w, h, base, amp, color, seed):
    r = random.Random(seed)
    pts = [(0, h)]
    phase = [r.random() * 6 for _ in range(3)]
    for x in range(0, w + 8, 8):
        y = base - amp * (0.5 * math.sin(x / w * 5 + phase[0]) + 0.3 * math.sin(x / w * 13 + phase[1]) + 0.2 * math.sin(x / w * 29 + phase[2]))
        pts.append((x, y))
    pts.append((w, h))
    d.polygon(pts, fill=color)

def lake(w, h, seed, warm):
    sky = [(0, (40, 70, 140)), (0.55, (250, 170, 110) if warm else (150, 200, 240)), (1, (60, 90, 120))]
    img = grad(w, h, sky)
    d = ImageDraw.Draw(img)
    sun = (int(w * 0.68), int(h * 0.42))
    d.ellipse([sun[0] - 38, sun[1] - 38, sun[0] + 38, sun[1] + 38], fill=(255, 230, 170) if warm else (255, 255, 235))
    mountains(d, w, h, h * 0.52, h * 0.16, (70, 80, 120), seed)
    mountains(d, w, h, h * 0.58, h * 0.08, (40, 60, 80), seed + 1)
    water = grad(w, int(h * 0.38), [(0, (90, 120, 160) if not warm else (200, 130, 110)), (1, (30, 50, 80))])
    img.paste(water, (0, int(h * 0.62)))
    d = ImageDraw.Draw(img)
    for i in range(14):
        y = int(h * 0.64) + i * 9
        d.line([(sun[0] - 50 + i * 2, y), (sun[0] + 50 - i * 2, y)], fill=(255, 220, 170), width=2)
    # small boat
    bx, by = int(w * 0.28), int(h * 0.74)
    d.polygon([(bx - 30, by), (bx + 30, by), (bx + 20, by + 10), (bx - 20, by + 10)], fill=(30, 30, 40))
    d.polygon([(bx, by - 40), (bx, by - 2), (bx + 24, by - 2)], fill=(245, 245, 240))
    return img.filter(ImageFilter.GaussianBlur(0.6))

def beach(w, h):
    img = grad(w, h, [(0, (60, 150, 230)), (0.45, (170, 220, 250)), (0.46, (20, 140, 180)), (0.62, (60, 190, 200)), (0.66, (240, 220, 170)), (1, (225, 195, 140))])
    d = ImageDraw.Draw(img)
    d.ellipse([w * 0.6, h * 0.08, w * 0.6 + 70, h * 0.08 + 70], fill=(255, 250, 220))
    for i in range(5):
        y = h * 0.63 + i * 3
        d.arc([-w * 0.2, y - 20, w * 1.2, y + 20], 0, 180, fill=(255, 255, 255), width=2)
    # palm
    tx, ty = w * 0.25, h * 0.75
    for k in range(20):
        d.ellipse([tx + k * 2.2 - 7, ty - k * 14 - 7, tx + k * 2.2 + 7, ty - k * 14 + 7], fill=(120, 80, 50))
    top = (tx + 44, ty - 280)
    for a in range(0, 360, 45):
        ex = top[0] + math.cos(math.radians(a)) * 110
        ey = top[1] + math.sin(math.radians(a)) * 50 + 30
        d.line([top, (ex, ey)], fill=(30, 120, 60), width=14)
    d.rectangle([w * 0.55, h * 0.8, w * 0.85, h * 0.83], fill=(230, 60, 90))
    return img

def wedding(w, h):
    img = grad(w, h, [(0, (90, 70, 55)), (1, (190, 160, 120))])
    d = ImageDraw.Draw(img)
    r = random.Random(7)
    for _ in range(60):
        x, y, s = r.random() * w, r.random() * h * 0.6, 6 + r.random() * 22
        d.ellipse([x - s, y - s, x + s, y + s], fill=(255, 230, 180))
    img = img.filter(ImageFilter.GaussianBlur(6))
    d = ImageDraw.Draw(img)
    # arch of flowers
    for a in range(0, 181, 6):
        x = w / 2 + math.cos(math.radians(a)) * w * 0.32
        y = h * 0.95 - math.sin(math.radians(a)) * h * 0.75
        c = (250, 250, 245) if a % 12 else (230, 150, 160)
        d.ellipse([x - 16, y - 16, x + 16, y + 16], fill=c)
    # two figures
    for cx, col in ((w * 0.44, (30, 30, 40)), (w * 0.56, (250, 248, 240))):
        d.ellipse([cx - 22, h * 0.42, cx + 22, h * 0.42 + 44], fill=(230, 190, 160))
        d.polygon([(cx - 45, h), (cx + 45, h), (cx + 26, h * 0.5), (cx - 26, h * 0.5)], fill=col)
    # old video look
    img = img.convert("L").convert("RGB")
    sep = Image.new("RGB", img.size, (112, 66, 20))
    return Image.blend(img, sep, 0.25)

def main(out):
    out = Path(out); out.mkdir(parents=True, exist_ok=True)
    W, H = 960, 540
    lake(W, H, 3, False).save(out / "day1.jpg", quality=90)
    lake(W, H, 9, True).save(out / "day2.jpg", quality=90)
    beach(540, 960).save(out / "beach.jpg", quality=90)
    wedding(768, 576).save(out / "wedding.jpg", quality=90)

if __name__ == "__main__":
    main(sys.argv[1])
