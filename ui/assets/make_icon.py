"""Ikona Wignera „Mgławica”: dwuramienna spirala cząstek na ciemnym kafelku.

Generuje wigner.ico (16–256 px) i wigner.png (256 px, do okien egui) obok skryptu.
Każdy rozmiar rysowany osobno w 8× nadpróbkowaniu; 16–32 px dostają uproszczoną
wersję (mniej, większych cząstek), bo pełna spirala zlewa się tam w plamę.

    .venv/Scripts/python ui/assets/make_icon.py
"""

import colorsys
import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

HERE = Path(__file__).resolve().parent
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
SS = 8  # nadpróbkowanie


def hsl(h, s, l, a=1.0):
    r, g, b = colorsys.hls_to_rgb(h / 360, l, s)
    return (round(r * 255), round(g * 255), round(b * 255), round(a * 255))


def lerp(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def dots(small):
    """Cząstki w układzie 0..256 (jak w projekcie): (x, y, promień, rgba)."""
    n = 60 if small else 70
    turns = 2.2 if small else 3.3
    out = []
    for arm in range(2):
        for i in range(n):
            t = i / n
            wob = 0.0 if small else math.sin(i * 12.9898 + arm * 4.1) * 0.5
            r = (12 + 92 * t) if small else (14 + 96 * t + wob * 8 * t)
            a = arm * math.pi + t * turns * math.pi + wob * 0.18
            x = 128 + r * math.cos(a)
            y = 128 + r * math.sin(a) * 0.86
            rad = (22 * (1 - t) + 9) if small else (7.5 * (1 - t) + 2.2)
            col = hsl(318 - 70 * t, 0.95, (86 - 26 * t) / 100, 1 - 0.55 * t)
            out.append((x, y, rad, col))
    return out


def render(size):
    small = size <= 32
    S = size * SS
    k = S / 256

    # kafelek: pionowy gradient przycięty do zaokrąglonego kwadratu
    margin = 4 if small else 8
    top, bot = (0x1C, 0x14, 0x33), (0x07, 0x06, 0x0D)
    grad = Image.new("RGBA", (S, S))
    gd = ImageDraw.Draw(grad)
    for y in range(S):
        gd.line([(0, y), (S, y)], fill=lerp(top, bot, y / (S - 1)) + (255,))
    mask = Image.new("L", (S, S), 0)
    m = margin * k
    ImageDraw.Draw(mask).rounded_rectangle([m, m, S - m, S - m], radius=(52 if small else 60) * k, fill=255)
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    img.paste(grad, (0, 0), mask)

    # poświata w środku
    glow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    gr = (62 if small else 56) * k
    ImageDraw.Draw(glow).ellipse([S / 2 - gr, S / 2 - gr, S / 2 + gr, S / 2 + gr], fill=(255, 155, 234, 70 if small else 120))
    glow = glow.filter(ImageFilter.GaussianBlur(S * 0.09))
    img = Image.alpha_composite(img, glow)

    # cząstki (każda osobno, żeby krycie się sumowało jak w SVG)
    layer = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    for x, y, r, col in dots(small):
        d = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        ImageDraw.Draw(d).ellipse([(x - r) * k, (y - r) * k, (x + r) * k, (y + r) * k], fill=col)
        layer = Image.alpha_composite(layer, d)
    img = Image.alpha_composite(img, layer)

    # jądro
    core = (15 if small else 11) * k
    ImageDraw.Draw(img).ellipse([S / 2 - core, S / 2 - core, S / 2 + core, S / 2 + core], fill=(255, 255, 255, 255))

    # nic poza kafelkiem
    img.putalpha(Image.composite(img.getchannel("A"), Image.new("L", (S, S), 0), mask))
    return img.resize((size, size), Image.LANCZOS)


def main():
    imgs = {s: render(s) for s in SIZES}
    big = imgs[256]
    big.save(HERE / "wigner.png")
    big.save(HERE / "wigner.ico", format="ICO", sizes=[(s, s) for s in SIZES], append_images=[imgs[s] for s in SIZES if s != 256])
    # podgląd: wszystkie rozmiary na ciemnym i jasnym tle (do oceny, nie do repo)
    w = sum(SIZES) + 16 * (len(SIZES) + 1)
    prev = Image.new("RGBA", (w, 2 * (256 + 32)), (32, 32, 32, 255))
    ImageDraw.Draw(prev).rectangle([0, 256 + 32, w, 2 * (256 + 32)], fill=(238, 240, 244, 255))
    for row in range(2):
        x = 16
        for s in SIZES:
            y = row * (256 + 32) + 16 + (256 - s) // 2
            prev.alpha_composite(imgs[s], (x, y))
            x += s + 16
    out = Path(__import__("tempfile").gettempdir()) / "wigner-icon-preview.png"
    prev.save(out)
    print("ok:", HERE / "wigner.ico", "| podgląd:", out)


if __name__ == "__main__":
    main()
