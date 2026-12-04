"""Draws Feder's app icon (feder.ico) from the feather in
crates/feder-config/ui/feather.svg: a white feather on a dark rounded square,
in the sizes Windows uses (16 to 256 px).

Usage: python scripts/make-icon.py   (needs Pillow)
"""

import math
import re
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
SVG = ROOT / "crates" / "feder-config" / "ui" / "feather.svg"
OUT = ROOT / "crates" / "feder-setup" / "assets" / "feder.ico"

SIZE = 1024  # drawn large, scaled down for every icon size
BACKGROUND = (24, 24, 27, 255)  # zinc-900
FOREGROUND = (250, 250, 250, 255)  # zinc-50
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]


def arc(x1, y1, rx, ry, phi, large, sweep, x2, y2, steps=24):
    """Points of an SVG elliptical arc (endpoint parameterisation)."""
    phi = math.radians(phi)
    cos, sin = math.cos(phi), math.sin(phi)
    dx, dy = (x1 - x2) / 2, (y1 - y2) / 2
    x1p, y1p = cos * dx + sin * dy, -sin * dx + cos * dy
    lam = x1p**2 / rx**2 + y1p**2 / ry**2
    if lam > 1:
        rx, ry = rx * math.sqrt(lam), ry * math.sqrt(lam)
    num = rx**2 * ry**2 - rx**2 * y1p**2 - ry**2 * x1p**2
    den = rx**2 * y1p**2 + ry**2 * x1p**2
    coef = math.sqrt(max(0.0, num / den)) * (-1 if large == sweep else 1)
    cxp, cyp = coef * rx * y1p / ry, -coef * ry * x1p / rx
    cx = cos * cxp - sin * cyp + (x1 + x2) / 2
    cy = sin * cxp + cos * cyp + (y1 + y2) / 2

    def angle(ux, uy, vx, vy):
        a = math.atan2(ux * vy - uy * vx, ux * vx + uy * vy)
        return a

    t1 = angle(1, 0, (x1p - cxp) / rx, (y1p - cyp) / ry)
    dt = angle((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry)
    if not sweep and dt > 0:
        dt -= 2 * math.pi
    elif sweep and dt < 0:
        dt += 2 * math.pi
    points = []
    for i in range(1, steps + 1):
        t = t1 + dt * i / steps
        x = cos * rx * math.cos(t) - sin * ry * math.sin(t) + cx
        y = sin * rx * math.cos(t) + cos * ry * math.sin(t) + cy
        points.append((x, y))
    return points


def subpaths(d):
    """Polygons of an SVG path with M, L, C, A, Z (absolute and relative)."""
    tokens = re.findall(r"[MLCAZmlcaz]|[-+]?(?:\d*\.\d+|\d+\.?)(?:[eE][-+]?\d+)?", d)
    paths, current = [], []
    x = y = 0.0
    start = (0.0, 0.0)
    i, cmd = 0, None
    while i < len(tokens):
        if re.fullmatch(r"[A-Za-z]", tokens[i]):
            cmd = tokens[i]
            i += 1
            if cmd in "Zz":
                paths.append(current)
                current = []
                x, y = start
                continue
        num = lambda k: float(tokens[i + k])
        rel = cmd.islower()
        c = cmd.upper()
        if c in "ML":
            nx, ny = num(0), num(1)
            if rel:
                nx, ny = x + nx, y + ny
            if c == "M":
                if current:
                    paths.append(current)
                current = [(nx, ny)]
                start = (nx, ny)
                cmd = "l" if rel else "L"
            else:
                current.append((nx, ny))
            x, y = nx, ny
            i += 2
        elif c == "C":
            pts = [num(k) for k in range(6)]
            if rel:
                pts = [p + (x if k % 2 == 0 else y) for k, p in enumerate(pts)]
            x1, y1, x2, y2, x3, y3 = pts
            for s in range(1, 25):
                t = s / 24
                u = 1 - t
                current.append((
                    u**3 * x + 3 * u * u * t * x1 + 3 * u * t * t * x2 + t**3 * x3,
                    u**3 * y + 3 * u * u * t * y1 + 3 * u * t * t * y2 + t**3 * y3,
                ))
            x, y = x3, y3
            i += 6
        elif c == "A":
            rx, ry, phi, large, sweep, nx, ny = (num(k) for k in range(7))
            if rel:
                nx, ny = x + nx, y + ny
            current.extend(arc(x, y, rx, ry, phi, int(large), int(sweep), nx, ny))
            x, y = nx, ny
            i += 7
        else:
            raise ValueError(f"unsupported command {cmd}")
    if current:
        paths.append(current)
    return paths


def main():
    d = re.search(r'\sd="([^"]+)"', SVG.read_text()).group(1)
    shapes = subpaths(d)
    image = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    draw.rounded_rectangle((0, 0, SIZE - 1, SIZE - 1), radius=SIZE * 0.22, fill=BACKGROUND)
    # The feather spans about 3..22 of the 24-unit view box; centre it at 70 %.
    scale = SIZE * 0.70 / 19.0
    offset = (SIZE - 19.0 * scale) / 2 - 3.0 * scale
    place = lambda p: (p[0] * scale + offset, p[1] * scale + offset)
    draw.polygon([place(p) for p in shapes[0]], fill=FOREGROUND)
    for hole in shapes[1:]:
        draw.polygon([place(p) for p in hole], fill=BACKGROUND)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    image.save(OUT, sizes=[(s, s) for s in SIZES])
    print(f"{OUT} ({OUT.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
