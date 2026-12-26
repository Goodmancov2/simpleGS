"""Draws the app icon: a ball made of splats, some of them loose, once for light and once for dark. Needs numpy and opencv.
python icon.py FOLDER: writes light.png, dark.png and preview.png there, and icon.icns (the light one) here"""
import cv2, numpy as np, os, subprocess, sys, tempfile
N = 1024; S = 824; M = 100  # Apple's grid: an 824 square in 1024
hexa = lambda h: np.array([int(h[k:k + 2], 16) for k in (1, 3, 5)]) / 255.0
# rounded square with Apple's soft corners, and transparent around it
g = (np.arange(N * 2) + .5) / 2 - N / 2; X, Y = np.meshgrid(np.abs(g), np.abs(g)); h = S / 2; k = 212.0; a = np.clip((X - (h - k)) / k, 0, None); b = np.clip((Y - (h - k)) / k, 0, None)
mask = cv2.resize(((a ** 2.8 + b ** 2.8 <= 1) & (X <= h) & (Y <= h)).astype(np.float32), (N, N), interpolation=cv2.INTER_AREA)

def draw(top, bottom, shade, ramp, shine):
    y = np.linspace(0, 1, N)[:, None, None]
    r = np.random.default_rng(7); pic = np.broadcast_to(hexa(top) * (1 - y) + hexa(bottom) * y, (N, N, 3)).copy()
    c, R = np.array([546.0, 512.0]), 262.0
    # the shadow on the ground
    gy, gx = np.mgrid[0:N, 0:N]
    sh = np.exp(-(((gx - c[0] - 10) / 215) ** 2 + ((gy - 806) / 30) ** 2)); pic = pic * (1 - .34 * sh[..., None]) + hexa(shade) * (.34 * sh[..., None])
    light = np.array([-.45, -.70, .56]); light /= np.linalg.norm(light)
    def colour(v): return np.array([np.interp(v, [a for a, _ in ramp], [hexa(b)[k] for _, b in ramp]) for k in range(3)])
    def put(at, long, short, turn, col, alpha, hard):
        w = int(long * 2.2) + 2; x0, y0 = int(at[0]) - w, int(at[1]) - w; a, b = max(0, x0), max(0, y0); e, f = min(N, x0 + 2 * w), min(N, y0 + 2 * w)
        if a >= e or b >= f: return
        yy, xx = np.mgrid[b:f, a:e]; dx, dy = xx - at[0], yy - at[1]; u = dx * np.cos(turn) + dy * np.sin(turn); v = -dx * np.sin(turn) + dy * np.cos(turn)
        d = np.sqrt((u / long) ** 2 + (v / short) ** 2); m = (alpha / (1 + np.exp((d - 1) * hard)))[..., None]
        pic[b:f, a:e] = pic[b:f, a:e] * (1 - m) + col * m
    all_ = []
    n = 440
    for k in range(n):  # evenly over a ball
        z = 1 - 2 * (k + .5) / n; t = k * 2.399963; q = np.sqrt(1 - z * z); p = np.array([q * np.cos(t), q * np.sin(t), z])
        if z < -.15: continue
        p = p + r.normal(0, .02, 3); p /= np.linalg.norm(p)
        loose = max(0.0, (-p[0] * .80 + p[1] * .45) - .42)  # the lower left comes apart
        v = np.clip(.16 + .80 * max(0, p @ light) + .05 * r.normal(), 0, 1)
        out = 1 + loose * r.uniform(.1, .95); at = c + p[:2] * R * out + np.array([-1, .30]) * loose * 34
        size = 33 * (1 - .75 * min(1, loose * 1.7)) * r.uniform(.85, 1.2)
        all_.append((p[2] - loose, at, size * 1.35, max(size * (.45 + .5 * p[2]), 5), np.arctan2(p[1], p[0]) + np.pi / 2, colour(v), .96, 9 if loose == 0 else 16))
    all_.append((.93, c.copy(), 30, 30, 0, colour(.16 + .80 * light[2]), 1, 9))  # the one point the spiral leaves open
    for s in sorted(all_, key=lambda s: s[0]): put(*s[1:])
    put(c + np.array([-100, -132]), 58, 34, -.62, np.ones(3), shine, 5)  # the shine
    whole = (np.dstack([np.clip(pic[..., ::-1], 0, 1), mask]) * 255 + .5).astype(np.uint8)
    return whole

def alone(*a):
    """Only the ball and its shadow, as macOS puts its own background behind it: worked out from the same picture on black and on white."""
    on = [draw(c, c, *a[2:])[..., :3].astype(float) / 255 for c in ("#000000", "#ffffff")]
    big = lambda p: cv2.resize(p[M:M + S, M:M + S], (N, N), interpolation=cv2.INTER_CUBIC)
    black, white = map(big, on); A = np.clip(1 - (white - black).mean(2, keepdims=True), 0, 1)
    return (np.dstack([np.where(A > .01, black / np.maximum(A, .01), 0).clip(0, 1), np.where(A > .01, A, 0)]) * 255 + .5).astype(np.uint8)

LIGHT = ("#ffffff", "#e3e3e6", "#6b6b70", [(0, "#0b0b0c"), (.25, "#1d1d1f"), (.55, "#444447"), (.8, "#7c7c80"), (1, "#a9a9ad")], .62)
DARK = ("#2c2c2e", "#111112", "#000000", [(0, "#4a4a4d"), (.25, "#77777b"), (.55, "#b4b4b8"), (.8, "#e2e2e5"), (1, "#ffffff")], .85)
light, dark = draw(*LIGHT), draw(*DARK)
d = tempfile.mkdtemp() + "/icon.iconset"; os.makedirs(d)
for s in (16, 32, 128, 256, 512):
    for m, e in ((1, ""), (2, "@2x")): cv2.imwrite(f"{d}/icon_{s}x{s}{e}.png", cv2.resize(light, (s * m, s * m), interpolation=cv2.INTER_AREA))
subprocess.run(["iconutil", "-c", "icns", d, "-o", "icon.icns"], check=True)
for n, o in (("light", light), ("dark", dark), ("light ball", alone(*LIGHT)), ("dark ball", alone(*DARK))): cv2.imwrite(f"{sys.argv[1]}/{n}.png", o)
# the file macOS takes the light, dark, tinted and clear icons from
subprocess.run(["clang", "-w", "-fobjc-arc", "-framework", "Foundation", "-framework", "ImageIO", "-framework", "CoreGraphics", "icon-pack.m", "-o", sys.argv[1] + "/pack"], check=True)
subprocess.run([sys.argv[1] + "/pack", sys.argv[1], "Assets.car", *LIGHT[:2], *DARK[:2]], check=True)
def on(o, s, back): i = cv2.resize(o, (s, s), interpolation=cv2.INTER_AREA).astype(float); m = i[..., 3:] / 255; return i[..., :3] * m + back * (1 - m)
sheet = np.full((420, 1120, 3), 235.0); sheet[:, 560:] = 40
for half, back, o in ((0, 235.0, light), (560, 40.0, dark)):
    x = half + 10
    for s in (400, 64, 32): sheet[10:10 + s, x:x + s] = on(o, s, back); x += s + 8
cv2.imwrite(sys.argv[1] + "/preview.png", sheet.astype(np.uint8))
