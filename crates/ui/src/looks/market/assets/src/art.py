import sys
from pathlib import Path

import numpy as np
from PIL import Image
from scipy.ndimage import gaussian_filter, zoom

OUT = Path(sys.argv[1])
OUT.mkdir(parents=True, exist_ok=True)
SS = 4
TAU = np.pi * 2


def rng(seed):
    return np.random.default_rng(seed)


def noise(h, w, scale, seed, wrap=True, aspect=1.0):
    r = rng(seed).standard_normal((h, w))
    n = gaussian_filter(r, (scale * aspect, scale), mode="wrap" if wrap else "reflect")
    return (n - n.mean()) / (n.std() + 1e-9)


def fbm(h, w, scale, seed, octaves=4, aspect=1.0):
    total = np.zeros((h, w))
    for i in range(octaves):
        total += noise(h, w, max(scale / 2**i, 0.5), seed + i, aspect=aspect) / 1.7**i
    return total / total.std()


def down(a, by=2):
    h, w = a.shape[0] // by * by, a.shape[1] // by * by
    return a[:h, :w].reshape(h // by, by, w // by, by).mean((1, 3))


def save(name, lum, alpha=None):
    l = (np.clip(lum, 0, 1) * 255).round().astype(np.uint8)
    if alpha is None:
        Image.fromarray(l, "L").save(OUT / f"{name}.png", optimize=True)
    else:
        a = (np.clip(alpha, 0, 1) * 255).round().astype(np.uint8)
        Image.merge("LA", [Image.fromarray(l), Image.fromarray(a)]).save(
            OUT / f"{name}.png", optimize=True
        )
    print(name, l.shape[::-1])


class Relief:
    def __init__(self, w, h):
        self.w, self.h = int(w * SS), int(h * SS)
        self.z = np.zeros((self.h, self.w))
        self.cover = np.zeros((self.h, self.w))

    def dot(self, x, y, r, base=0.0, flat=1.0):
        x, y, r = x * SS, y * SS, max(r * SS, 0.8)
        x0, x1 = max(int(x - r - 1), 0), min(int(x + r + 2), self.w)
        y0, y1 = max(int(y - r - 1), 0), min(int(y + r + 2), self.h)
        if x0 >= x1 or y0 >= y1:
            return
        yy, xx = np.mgrid[y0:y1, x0:x1]
        d2 = (xx - x) ** 2 + (yy - y) ** 2
        inside = d2 < r * r
        h = np.where(inside, base * SS + flat * np.sqrt(np.maximum(r * r - d2, 0)), 0)
        self.z[y0:y1, x0:x1] = np.maximum(self.z[y0:y1, x0:x1], h)
        self.cover[y0:y1, x0:x1] = np.maximum(self.cover[y0:y1, x0:x1], inside)

    def stroke(self, pts, radii, base=0.0, flat=1.0, mirror=False):
        pts = np.asarray(pts, float)
        radii = np.broadcast_to(np.asarray(radii, float), len(pts))
        for i in range(len(pts) - 1):
            a, b = pts[i], pts[i + 1]
            n = max(int(np.hypot(*(b - a)) * SS / 1.5), 1)
            for t in np.linspace(0, 1, n, endpoint=False):
                x, y = a + (b - a) * t
                r = radii[i] + (radii[i + 1] - radii[i]) * t
                self.dot(x, y, r, base, flat)
                if mirror:
                    self.dot(self.w / SS - x, y, r, base, flat)

    def leaf(self, x, y, angle, length, width, curl=0.0, base=0.0, flat=0.8, mirror=False):
        t = np.linspace(0, 1, 14)
        a = angle + curl * t
        step = length / 13
        xs = x + np.concatenate([[0], np.cumsum(np.cos(a[:-1]) * step)])
        ys = y + np.concatenate([[0], np.cumsum(np.sin(a[:-1]) * step)])
        r = width * np.sin(np.pi * np.clip(t * 0.9 + 0.1, 0, 1)) ** 0.75 + 0.15
        self.stroke(np.c_[xs, ys], r, base, flat, mirror)

    def acanthus(self, x, y, angle, size, side=1, base=0.0, mirror=False):
        for k, (da, l, w) in enumerate(
            [(0.0, 1.0, 0.17), (0.55, 0.8, 0.15), (-0.5, 0.78, 0.14), (1.05, 0.55, 0.12), (-1.0, 0.5, 0.11)]
        ):
            self.leaf(x, y, angle + side * da, size * l, size * w, side * (0.9 - 0.25 * k), base + 0.12 * (5 - k), 0.7, mirror)

    def spiral(self, x, y, r0, turns, start, hand=1, width=2.0, base=0.0, mirror=False):
        t = np.linspace(0, 1, int(26 * turns) + 2)
        rad = r0 * (1 - t) ** 1.15 + r0 * 0.1
        a = start + hand * TAU * turns * t
        pts = np.c_[x + rad * np.cos(a), y + rad * np.sin(a)]
        self.stroke(pts, width * (1 - 0.55 * t), base, 0.9, mirror)
        self.dot(x, y, r0 * 0.24, base + 0.5, 0.9)
        if mirror:
            self.dot(self.w / SS - x, y, r0 * 0.24, base + 0.5, 0.9)
        return pts

    def light(self, direction=(-0.45, -0.75, 0.62), depth=1.0, spec=0.35, rough=0.03, seed=5, ao=9):
        z = gaussian_filter(self.z, 0.9) * depth
        z = z + fbm(self.h, self.w, 5, seed, 4) * rough * SS
        gy, gx = np.gradient(z)
        n = np.dstack([-gx, -gy, np.ones_like(z)])
        n /= np.linalg.norm(n, axis=2, keepdims=True)
        l = np.asarray(direction, float)
        l /= np.linalg.norm(l)
        diff = np.clip(n @ l, 0, 1)
        half = l + np.array([0, 0, 1.0])
        half /= np.linalg.norm(half)
        shine = np.clip(n @ half, 0, 1) ** 26
        occl = gaussian_filter(z, ao * SS / 4) - z
        shade = 1 / (1 + np.clip(occl, 0, None) * 0.16)
        return (0.12 + 0.88 * diff) * shade + spec * shine * shade


def cloth():
    n = 512
    threads = noise(n, n, 0.9, 1, aspect=26)
    weave = noise(n, n, 0.6, 2, aspect=5)
    cloud = fbm(n, n, 46, 3, 3)
    save("cloth", 0.42 + 0.1 * threads + 0.07 * weave + 0.09 * cloud)


def leafgold():
    h, w = 160, 512
    big = fbm(h, w, 30, 11, 3)
    grain = fbm(h, w, 5, 21, 5)
    fine = noise(h, w, 0.75, 31)
    z = fbm(h, w, 8, 61, 4)
    gy, gx = np.gradient(z)
    facet = np.clip((-gx - gy) * 0.42, -0.12, 0.16)
    flake = np.clip(fbm(h, w, 2.6, 41, 3) - 0.75, 0, 1.2)
    seam = np.clip(1 - np.abs(fbm(h, w, 11, 71, 4)) * 7, 0, 1)
    worn = np.clip(fbm(h, w, 4.5, 51, 5) + 0.35 * big - 1.25, 0, 1.0)
    grit = noise(h, w, 1.3, 81)
    crease = 1 - np.clip(np.abs(fbm(h, w, 5.5, 91, 4)) * 2.6, 0, 1)
    yy = np.linspace(-1, 1, h)[:, None]
    save(
        "leaf",
        0.87 + 0.05 * big + 0.055 * grain + 0.055 * fine + 0.075 * grit + 1.25 * facet + 0.17 * flake
        + 0.15 * (crease - 0.35) - 0.12 * seam - 0.50 * worn - 0.09 * np.abs(yy) ** 3,
    )


def damask():
    w, h = 256, 28
    r = Relief(w * 3, h)
    for tile in range(3):
        ox = tile * w
        for i in range(4):
            x = ox + 20 + i * 64
            up = i % 2 == 0
            y = 9 if up else 19
            hand = 1 if up else -1
            r.spiral(x, y, 11, 1.6, np.pi * (0.1 if up else 0.9), hand, 1.7)
            r.stroke(
                [(x + 11, y), (x + 24, 14 + hand * 5), (x + 40, 14 + hand * 2), (x + 53, 28 - y)],
                [1.6, 2.0, 1.8, 1.5],
            )
            r.acanthus(x + 26, 14 + hand * 4, -hand * 0.5, 17, hand)
            r.acanthus(x + 40, 14, np.pi - hand * 0.8, 14, -hand)
    lit = r.light(depth=0.55, spec=0.15, rough=0.05, ao=5)
    lit = down(lit[:, w * SS : 2 * w * SS])
    lit = (lit - lit.mean()) / lit.std()
    H, W = lit.shape
    threads = noise(H, W, 0.7, 61, aspect=8)
    y = (np.arange(H) + 0.5) / H
    body = np.where(y < 0.5, 0.40 - 0.10 * y, 0.27 - 0.12 * (y - 0.5))
    img = body[:, None] + 0.05 * lit * np.where(y < 0.5, 1, 0.55)[:, None] + 0.02 * threads
    img *= (1 + 0.12 * noise(H, W, 60, 62))
    save("damask", img)


def frieze():
    w, h = 592, 112
    r = Relief(w, h)
    c = w / 2

    def arc(cx, cy, rad, a0, a1, width, base=0.0, mirror=True):
        a = np.linspace(a0, a1, max(int(abs(a1 - a0) * rad / 3), 6))
        r.stroke(np.c_[cx + rad * np.cos(a), cy + rad * np.sin(a)], width, base, 0.8, mirror)

    for cx in (58, 190):
        for rad, width in ((78, 1.5), (72, 0.7), (50, 1.1), (30, 0.9)):
            arc(cx, 112, rad, np.pi, TAU, width)
        for k in range(7):
            a = np.pi + np.pi * (k + 0.5) / 7
            x, y = cx + 61 * np.cos(a), 112 + 61 * np.sin(a)
            for q in range(4):
                b = q * TAU / 4 + a
                arc(x + 4.2 * np.cos(b), y + 4.2 * np.sin(b), 3.9, 0, TAU, 0.6)
            a = np.pi + np.pi * k / 7
            r.stroke(
                [(cx + 50 * np.cos(a), 112 + 50 * np.sin(a)), (cx + 72 * np.cos(a), 112 + 72 * np.sin(a))],
                0.9, 0, 0.8, True,
            )
    g = rng(77)
    for cx in (124,):
        for rad, width in ((118, 1.3), (110, 0.7)):
            arc(cx, 150, rad, np.pi * 1.12, np.pi * 1.88, width)
    rose = 52
    for rad, width in ((49, 1.5), (45, 0.7), (18, 1.2), (14.5, 0.6)):
        arc(c, rose, rad, 0, TAU, width, 0.6, False)
    for k in range(12):
        a = k * TAU / 12
        arc(c + 31.5 * np.cos(a), rose + 31.5 * np.sin(a), 8.0, 0, TAU, 1.0, 0.4, False)
        a += TAU / 24
        r.stroke(
            [(c + 18 * np.cos(a), rose + 18 * np.sin(a)), (c + 45 * np.cos(a), rose + 45 * np.sin(a))],
            0.8, 0.2, 0.8,
        )
    for x, y, rad in ((c - 74, 26, 15), (c - 108, 14, 13), (c - 142, 24, 16), (c - 232, 26, 17)):
        arc(x, y, rad, 0, TAU, 1.1, 0.2)
        arc(x, y, rad - 3.5, 0, TAU, 0.6, 0.2)
    back = r.z.copy()
    r.z[:] = 0
    r.cover[:] = 0
    for i in range(46):
        x = g.uniform(6, c - 62)
        y = g.uniform(6, 92)
        a = g.uniform(0, TAU)
        size = g.uniform(11, 19)
        if i % 3:
            r.acanthus(x, y, a, size, 1 if g.random() < 0.5 else -1, 0, True)
        else:
            r.spiral(x, y, size * 0.5, 1.4, a, 1 if g.random() < 0.5 else -1, 1.6, 0, True)
    middle, middle_cover = r.z.copy(), gaussian_filter(r.cover, 1.0)
    r.z[:] = 0
    r.cover[:] = 0

    stem = [(c - 40, 46), (c - 62, 36), (c - 90, 30), (c - 118, 38), (c - 146, 48), (c - 176, 40), (c - 204, 36), (c - 232, 52), (c - 252, 70)]
    t = np.linspace(0, len(stem) - 1, 90)
    k = np.arange(len(stem))
    from scipy.interpolate import CubicSpline

    sx, sy = CubicSpline(k, [p[0] for p in stem]), CubicSpline(k, [p[1] for p in stem])
    r.stroke(np.c_[sx(t), sy(t)], np.linspace(4.2, 2.6, 90), 1.5, 0.9, True)
    for x, y, rad, start, hand, turns in [
        (c - 96, 14, 13, 1.2, 1, 1.5),
        (c - 150, 26, 15, 1.1, 1, 1.6),
        (c - 208, 18, 14, 1.3, 1, 1.5),
        (c - 226, 80, 21, -1.2, -1, 1.7),
        (c - 268, 38, 18, 0.7, 1, 1.6),
        (c - 200, 58, 11, -0.6, -1, 1.4),
        (c - 262, 96, 13, -1.4, -1, 1.4),
    ]:
        r.spiral(x, y, rad, turns, start, hand, 3.0, 1.0, True)
        for q in range(5):
            b = start + q * TAU / 5
            r.leaf(x + rad * 0.9 * np.cos(b), y + rad * 0.9 * np.sin(b), b + hand * 0.9, rad * 0.8, rad * 0.2, hand * 0.8, 0.8, 0.8, True)
    for x, y, ang, size, side in [
        (c - 66, 33, -2.5, 27, 1), (c - 80, 32, 2.5, 22, -1), (c - 116, 38, -2.2, 26, -1), (c - 124, 42, 2.4, 24, 1),
        (c - 170, 41, -2.4, 26, 1), (c - 178, 42, 2.0, 26, -1), (c - 214, 40, -2.0, 24, -1), (c - 240, 56, 3.0, 26, 1),
        (c - 250, 66, 1.9, 26, -1), (c - 244, 60, -2.4, 24, 1), (c - 282, 60, -1.4, 22, -1), (c - 285, 78, 1.8, 24, 1),
        (c - 190, 78, 2.6, 22, -1), (c - 186, 96, 2.9, 20, 1),
    ]:
        r.acanthus(x, y, ang, size, side, 1.4, True)

    r.stroke([(c, 50), (c, 16)], [4.6, 2.6], 5, 1.0)
    for y, rad in ((44, 6.4), (36, 4.4), (17, 4.6)):
        r.dot(c, y, rad, 5, 1.0)
    r.stroke([(c, 15), (c, 3)], [2.6, 0.5], 5, 1.0)
    for s in (0, 1):
        a = np.linspace(0, 1, 26)
        bx = c - 46 * a
        by = 19 - 7 * np.sin(a * np.pi * 0.95) + 5 * a
        r.stroke(np.c_[bx, by], np.linspace(3.2, 1.7, 26), 5, 1.0, True)
        r.spiral(c - 48, 21, 4.6, 1.1, -0.4, -1, 1.4, 5, True)
        for dx in (-9, 0, 9):
            r.stroke([(c - 46, 23), (c - 46 + dx, 41)], 0.7, 4.6, 1.0, True)
        bowl = np.linspace(-1, 1, 25)
        for row in range(7):
            f = row / 6
            half = 12.5 * np.sqrt(1 - (f * 0.96) ** 2)
            r.stroke(np.c_[c - 46 + bowl * half, np.full(25, 41 + f * 7.5)], 1.7, 4.5 + 1.8 * f, 1.0, True)
        r.stroke([(c - 60, 41), (c - 32, 41)], 1.5, 6.4, 1.0, True)
    front = r.z.copy()
    cover = gaussian_filter(r.cover, 1.0)

    r.z = back
    wall = r.light(depth=1.0, spec=0.2, rough=0.12, ao=8, seed=71)
    r.z = middle
    deep = r.light(depth=1.0, spec=0.25, rough=0.09, ao=12, seed=75)
    r.z = front
    carved = r.light(direction=(-0.35, -0.85, 0.42), depth=1.1, spec=0.62, rough=0.085, ao=16, seed=81)
    yy, xx = np.mgrid[0 : r.h, 0 : r.w] / SS
    contact = gaussian_filter(r.cover, 3.2 * SS)
    near = gaussian_filter(middle_cover, 2.4 * SS)
    lit = 0.34 + 0.30 * np.exp(-(((xx - c) / 62) ** 2))
    lum = wall * lit * (1 - 0.5 * near) * (1 - middle_cover) + deep * 0.42 * middle_cover
    carved = carved * (1 + 0.55 * np.exp(-(((xx - c) / 58) ** 4)))
    lum = lum * (1 - 0.74 * contact) * (1 - cover) + carved * cover
    dx = np.abs(xx - c)
    glow = np.exp(-((dx / 170) ** 2)) * 0.62 + 0.46
    lum *= glow
    lum *= np.clip(1.14 - 0.36 * (yy / h) ** 1.6, 0, 1.2)
    lum *= 1 + 0.10 * fbm(r.h, r.w, 34, 91, 3)
    lum *= np.clip((xx + 6) / 34, 0, 1) * np.clip((w + 6 - xx) / 34, 0, 1)
    lum = np.clip(lum, 0, 1.15)
    save("frieze", down(lum ** 1.22) * 1.06)

    side = np.abs(xx - c)
    beam = 19 - 7 * np.sin(np.clip(side / 46, 0, 1) * np.pi * 0.95) + 5 * np.clip(side / 46, 0, 1)
    root = np.maximum(beam, 14) + 13 + 9 * np.clip((side - 46) / 30, 0, 1)
    up = root - yy
    sway = 5.0 * fbm(r.h, r.w, 9, 311, 3)
    from scipy.ndimage import map_coordinates

    tall = gaussian_filter(rng(318).standard_normal((r.h, r.w)), (30, 7.0), mode="wrap")
    fine = gaussian_filter(rng(319).standard_normal((r.h, r.w)), (13, 3.0), mode="wrap")
    tall, fine = tall / tall.std(), fine / fine.std()
    lean = np.sign(xx - c) * np.clip(up, 0, 40) * 0.35 * SS
    grid = [np.arange(r.h)[:, None] + 0 * xx, np.arange(r.w)[None, :] - lean + sway * SS]
    tall = map_coordinates(tall, grid, order=1, mode="wrap")
    fine = map_coordinates(fine, grid, order=1, mode="wrap")
    span = np.exp(-(((side - 33) / 21) ** 2))
    rise = np.clip((up + 4) / 9, 0, 1) * np.clip(1.15 - up / 36, 0, 1)
    heat = span * rise * 1.9 + 0.42 * tall + 0.26 * fine - 1.15
    core = np.clip(heat / 0.75, 0, 1)
    core = core * core * (3 - 2 * core)
    lace = np.exp(-(((heat - 0.06) / 0.09) ** 2)) * np.clip(span * rise * 1.6, 0, 1)
    fire = (0.95 * core + 0.42 * lace) * np.clip(span * 5, 0, 1)
    d = np.hypot(side, yy - 30)
    fire = fire + 0.05 * np.exp(-((d / 50) ** 2))
    fire *= np.clip((yy - 0.5) / 5, 0, 1)
    solid = gaussian_filter(r.cover, 0.6 * SS)
    rim = cover * np.clip(1 - solid, 0, 1) * 2.1 * np.exp(-((side / 74) ** 2)) * np.clip((64 - yy) / 40, 0, 1)
    fire = fire * (1 - cover) + rim
    save("fire", down(np.clip(fire, 0, 1)))


def brackets():
    w, h = 74, 54
    r = Relief(w, h)
    top, bot, left = 5.0, h - 5.0, 17.0
    for off, rad in ((0, 1.25), (3.2, 0.7)):
        r.stroke([(left + off, top + off), (w + 4, top + off)], rad, 0, 1.0)
        r.stroke([(left + off, bot - off), (w + 4, bot - off)], rad, 0, 1.0)
        r.stroke([(left + off, top + off), (left + off, bot - off)], rad, 0, 1.0)
    a = np.linspace(np.pi / 2, np.pi * 1.5, 40)
    for rad, wd in ((14.5, 1.5), (11.0, 0.8)):
        r.stroke(np.c_[left + 2 + rad * np.cos(a), h / 2 + rad * 1.12 * np.sin(a)], wd, 0.6, 1.0)
    for s in (1, -1):
        cy = h / 2 - s * 0
        y = lambda v: cy + s * v
        r.spiral(left + 8, y(-15), 6.2, 1.3, 1.2 * s, -s, 1.25, 0.8)
        r.spiral(left + 21, y(-19), 4.4, 1.2, 2.2 * s, s, 1.0, 0.8)
        r.stroke([(left + 2, y(-8)), (left + 10, y(-9)), (left + 15, y(-15)), (left + 27, y(-18)), (left + 36, y(-22))], [1.5, 1.3, 1.2, 1.0, 0.4], 0.8, 1.0)
        for x0, y0, ang, size in ((left + 5, -9, 0.2, 11), (left + 13, -13, 0.5, 9), (left + 25, -19, 0.35, 10), (left + 2, -20, 2.7, 9), (left - 4, -15, 2.2, 8)):
            for d in (0, 0.7, -0.7):
                r.leaf(x0, y(y0), s * (ang + d), size * (1 - 0.3 * abs(d)), size * 0.15, s * 0.7, 0.5, 0.9)
        r.leaf(left - 3, y(-19), s * -2.4, 13, 1.5, s * -0.5, 0.4, 1.0)
    for ang in (0, 0.45, -0.45):
        r.leaf(left - 8, h / 2, ang, 17 if ang == 0 else 12, 1.8, 0, 0.9, 1.0)
    r.dot(left - 11, h / 2, 2.4, 1.2, 1.0)
    lum = r.light(direction=(-0.4, -0.8, 0.45), depth=1.0, spec=0.7, rough=0.02, ao=5, seed=111)
    cover = gaussian_filter(r.cover, 1.0)
    shadow = np.clip(gaussian_filter(r.cover, 1.7 * SS) * 1.25, 0, 0.85)
    save("bracket", down(lum * cover * 0.95), down(np.maximum(cover, shadow)))


def plate_ends():
    w, h = 66, 50

    def shell(kind):
        r = Relief(w, h)
        cy = h / 2
        a = np.linspace(np.pi / 2, np.pi * 1.5, 48)
        lines = {"leaf": ((23.6, 0.8), (19.8, 0.95)), "lattice": ((22.4, 1.0),), "plain": ((23.4, 0.8), (20.2, 0.7))}[kind]
        for rad, wd in lines:
            cx = 24.6
            r.stroke(np.c_[cx + rad * np.cos(a), cy + rad * np.sin(a)], wd, 0.4, 1.0)
            r.stroke([(cx, cy - rad), (w + 4, cy - rad)], wd, 0.4, 1.0)
            r.stroke([(cx, cy + rad), (w + 4, cy + rad)], wd, 0.4, 1.0)
        if kind == "leaf":
            r.stroke([(1, cy), (34, cy)], [0.7, 1.3], 0.9, 1.0)
            for x, rad in ((30, 2.3), (35.5, 2.9), (40, 1.7)):
                r.dot(x, cy, rad, 1.4, 1.0)
            r.leaf(36, cy, 0, 15, 2.1, 0, 1.2, 1.0)
            for s in (1, -1):
                r.leaf(32, cy, s * 1.1, 6, 1.2, s * -0.6, 1.0, 1.0)
                r.leaf(39, cy, s * 1.9, 4.5, 1.0, s * -0.6, 1.0, 1.0)
                r.stroke([(9, cy + s * 1.5), (15, cy + s * 8), (22, cy + s * 13), (27, cy + s * 14.5)], [0.6, 1.3, 1.6, 1.8], 0.8, 1.0)
                r.spiral(27, cy + s * 12, 4.4, 1.2, s * 1.2, -s, 1.4, 1.0)
                for x, y, ang, size in ((14, 7, 0.5, 9), (19, 11, 0.2, 10), (22, 13, 1.3, 7), (25, 7, -0.6, 7), (12, 4, 1.0, 9), (29, 9, -0.1, 6)):
                    r.acanthus(x, cy + s * y, s * ang, size, s, 0.6)
        elif kind == "lattice":
            for s in (1, -1):
                y = lambda v: cy + s * v
                r.stroke([(1, y(0)), (13, y(-3)), (22, y(-11)), (27, y(-19)), (31, y(-22))], [0.9, 1.4, 1.5, 1.2, 0.8], 0.8, 1.0)
                r.stroke([(1, y(-7)), (9, y(-9)), (17, y(-16)), (20, y(-23))], [0.8, 1.2, 1.2, 0.8], 0.9, 1.0)
                b = np.linspace(0, TAU, 30)
                r.stroke(np.c_[9 + 6.2 * np.cos(b), y(-16) + 5.6 * np.sin(b)], 1.0, 0.7, 1.0)
                r.stroke(np.c_[25 + 5.6 * np.cos(b * 0.5 + np.pi), y(-10) + s * -5.5 * np.sin(b * 0.5)], 1.3, 0.9, 1.0)
                r.stroke(np.c_[34.5 + 5.2 * np.cos(b * 0.5 + np.pi), y(-9.5) + s * -5.2 * np.sin(b * 0.5)], 1.3, 0.9, 1.0)
                r.stroke([(14, y(-1)), (21, y(-7)), (30, y(-8.5)), (39, y(-7)), (46, y(-3)), (54, y(0))], [0.9, 1.5, 1.7, 1.6, 1.5, 0.5], 1.1, 1.0)
                r.stroke([(20, y(0)), (28, y(-4)), (36, y(-3.4)), (43, y(0))], [0.6, 1.1, 1.1, 0.6], 1.0, 1.0)
        else:
            r.stroke([(4, cy), (28, cy)], [0.4, 1.0], 0.8, 1.0)
            r.leaf(26, cy, 0, 15, 1.9, 0, 1.0, 1.0)
            for s in (1, -1):
                r.leaf(27, cy, s * 0.95, 9, 1.4, s * -0.8, 0.9, 1.0)
                r.leaf(24, cy, s * 1.9, 8, 1.3, s * -0.7, 0.8, 1.0)
        lum = r.light(direction=(-0.3, -0.85, 0.45), depth=1.0, spec=0.65, rough=0.015, ao=4, seed=121)
        yy, xx = np.mgrid[0 : r.h, 0 : r.w] / SS
        lum *= np.where(yy < cy, 1.0, 0.62)
        cover = gaussian_filter(r.cover, 1.0)
        outer = lines[0][0]
        corner = (xx < 24.6) & (np.hypot(xx - 24.6, yy - cy) > outer)
        base = np.where(corner, 0.20 + 0.05 * fbm(r.h, r.w, 9, 131, 3), 0.02) * np.where(yy < cy, 1, 0.75)
        shadow = np.clip(gaussian_filter(r.cover, 1.5 * SS) * 1.1, 0, 0.7)
        alpha = np.maximum(cover, np.where(corner, 1.0, shadow))
        save(f"plate_{kind}", down(np.where(cover > 0.02, lum * cover + base * (1 - cover), base)), down(alpha))

    for kind in ("leaf", "lattice", "plain"):
        shell(kind)

    r = Relief(144, 50)
    for i in range(4):
        x = i * 48
        for s in (1, -1):
            r.stroke([(x + 24, 25 + s * 2), (x + 12, 25 + s * 14), (x, 25 + s * 2)], [0.9, 0.5, 0.9], 0, 1.0)
            r.leaf(x, 25, s * np.pi / 2, 15, 2.4, 0.0, 0.2, 0.7)
            r.leaf(x, 25, s * (np.pi / 2 - 0.5), 13, 1.6, s * 0.5, 0.2, 0.7)
            r.leaf(x, 25, s * (np.pi / 2 + 0.5), 13, 1.6, s * -0.5, 0.2, 0.7)
    lum = down(r.light(depth=0.7, spec=0.2, rough=0.03, ao=5, seed=141)[:, 48 * SS : 96 * SS])
    lift = np.abs(lum - np.median(lum))
    save("plate_mid", np.clip(lift / np.percentile(lift, 99.3) - 0.12, 0, 1))


def corner():
    n = 40
    r = Relief(n, n)
    r.stroke([(1.2, 1), (1.2, 39)], [1.0, 0.3], 0, 1.0)
    r.stroke([(1, 1.2), (39, 1.2)], [1.0, 0.3], 0, 1.0)
    r.stroke([(3.6, 3.6), (3.6, 27)], [0.6, 0.25], 0, 1.0)
    r.stroke([(3.6, 3.6), (27, 3.6)], [0.6, 0.25], 0, 1.0)
    for a, b in ((0, 1), (1, 0)):
        p = lambda x, y: (x, y) if a == 0 else (y, x)
        r.spiral(*p(14, 7.5), 3.6, 1.3, 2.0 if a else -0.4, 1 if a else -1, 0.75)
        r.spiral(*p(22.5, 5.6), 2.4, 1.2, 1.0, 1 if a else -1, 0.6)
        for x, y, ang, size in ((6, 6, 0.75, 9), (17, 5, 0.9, 6.5), (27, 3.4, 0.5, 6.5), (9, 4, 1.1, 7), (32, 2.2, 0.4, 5)):
            px, py = p(x, y)
            r.leaf(px, py, ang if a == 0 else np.pi / 2 - ang, size, 0.85, 0.4 if a == 0 else -0.4, 0.2, 1.0)
    r.dot(6.4, 6.4, 1.8, 0.6, 1.0)
    lum = r.light(depth=1.0, spec=0.5, rough=0.01, ao=4, seed=151)
    cover = gaussian_filter(r.cover, 0.9)
    save("corner", down(lum * cover), down(cover))


def button_cap():
    w, h = 26, 40
    r = Relief(w, h)
    cy = h / 2
    r.stroke([(26 + 3, 2.2), (7, 2.2), (4.4, 3.2), (3.2, 6), (3.2, cy - 10), (4.2, cy - 5), (7.6, cy)], [0.85] * 6 + [1.1], 0.3, 1.0)
    r.stroke([(26 + 3, h - 2.2), (7, h - 2.2), (4.4, h - 3.2), (3.2, h - 6), (3.2, cy + 10), (4.2, cy + 5), (7.6, cy)], [0.85] * 6 + [1.1], 0.3, 1.0)
    for s in (1, -1):
        y = lambda v: cy + s * v
        r.spiral(7.4, y(-13.4), 2.9, 1.0, s * 2.4, s, 0.9, 0.5)
        r.leaf(8, y(-16.6), s * 0.25, 9, 1.0, s * -0.3, 0.4, 1.0)
        r.leaf(4.2, y(-10), s * 1.25, 8, 0.95, s * -0.5, 0.4, 1.0)
        r.leaf(5.8, y(-4.5), s * -1.9, 6, 0.8, s * 0.3, 0.4, 1.0)
    r.dot(7.6, cy, 1.5, 0.8, 1.0)
    lum = r.light(direction=(-0.3, -0.85, 0.45), depth=1.0, spec=0.6, rough=0.01, ao=4, seed=161)
    cover = gaussian_filter(r.cover, 0.8)
    shadow = np.clip(gaussian_filter(r.cover, 1.0 * SS) * 1.1, 0, 0.7)
    save("cap", down(lum * cover), down(np.maximum(cover, shadow)))


def disc():
    n = 32
    N = n * SS
    yy, xx = (np.mgrid[0:N, 0:N] + 0.5) / SS - n / 2
    d = np.hypot(xx, yy)
    marble = fbm(N, N, 13, 171, 4)
    dome = np.clip(1 - (np.hypot(xx + 1.2, yy + 2.0) / 15) ** 2, 0, 1)
    lum = 0.26 + 0.20 * marble + 0.26 * dome + 0.20 * np.clip((yy + 1) / 13, 0, 1) - 0.34 * np.clip((d - 9.5) / 4, 0, 1)
    save("disc", down(lum), down(np.clip((13.8 - d) * SS + 0.5, 0, 1)))
    r = Relief(n, n)
    a = np.linspace(0, TAU, 90)
    r.stroke(np.c_[16 + 13.4 * np.cos(a), 16 + 13.4 * np.sin(a)], 0.95, 0, 1.0)
    for k in range(12):
        b = k * TAU / 12
        r.stroke([(16 + 13 * np.cos(b), 16 + 13 * np.sin(b)), (16 + 10.8 * np.cos(b), 16 + 10.8 * np.sin(b))], [0.6, 0.12], 0, 1.0)
    lum = r.light(depth=1.0, spec=0.8, rough=0.01, ao=3, seed=181)
    cover = gaussian_filter(r.cover, 0.8)
    save("ring", down(lum * cover), down(np.maximum(cover, np.clip(gaussian_filter(r.cover, SS) * 1.0, 0, 0.55))))


def orbs():
    n = 24
    for i, (name, sides, lumps, tone) in enumerate((("exalted", 9, 1.3, 0.0), ("divine", 6, 0.8, 0.05), ("chaos", 5, 1.7, -0.03), ("coin", 12, 0.5, 0.0))):
        N = n * SS
        yy, xx = (np.mgrid[0:N, 0:N] + 0.5) / SS - n / 2
        ang = np.arctan2(yy, xx)
        d = np.hypot(xx, yy)
        edge = 9.6 + 0.5 * np.sin(sides * ang + i) + 0.35 * np.sin((sides * 2 + 1) * ang)
        ball = np.sqrt(np.clip(1 - (d / edge) ** 2, 0, 1)) * 9
        r = rng(200 + i)
        pts = r.uniform(-8.5, 8.5, (sides * 3 + 6, 2))
        dist = np.sort(np.stack([np.hypot(xx - px, yy - py) for px, py in pts]), axis=0)
        facet = np.clip(dist[1] - dist[0], 0, 2.2)
        z = (ball + facet * 0.55 * lumps + fbm(N, N, 3, 210 + i, 3) * 0.16) * SS
        gy, gx = np.gradient(gaussian_filter(z, 1.2))
        nrm = np.dstack([-gx, -gy, np.ones_like(z)])
        nrm /= np.linalg.norm(nrm, axis=2, keepdims=True)
        l = np.array([-0.5, -0.65, 0.57])
        diff = np.clip(nrm @ l, 0, 1)
        spec = np.clip(nrm @ (np.array([-0.27, -0.35, 0.9])), 0, 1) ** 22
        lum = 0.10 + 0.62 * diff + 0.45 * spec - 0.25 * np.clip(0.5 - facet, 0, 1) + tone
        rim = np.clip((xx * 0.5 + yy * 0.7) / 10, 0, 1) * np.clip((d - 6.5) / 3, 0, 1) * 0.16
        save(f"orb_{name}", down(lum + rim), down(np.clip((edge - d) * SS * 0.7 + 0.5, 0, 1)))


for f in (cloth, leafgold, damask, frieze, brackets, plate_ends, corner, button_cap, disc, orbs):
    f()
