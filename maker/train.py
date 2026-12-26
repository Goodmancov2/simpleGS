"""Trains a splat on an NVIDIA card with gsplat.

- MCMC densification (Kheradmand et al. 2024) with a fixed limit, so that memory stays predictable. Half of the splats
  that move or come new go where the picture is most wrong (see grow.py).
- Splats are drawn the way viewers draw them, so what is trained is what is seen, and their colours stay within what
  viewers can show.
- Each photo gets a small correction for brightness: the camera re-exposes as it moves, and left in, that is explained
  with haze.
- Faint patterns count too: to the usual measure, a smooth panel is as good as one with raindrops on it.
- Smeared photos help to place the cameras but would teach the splat to be soft, so they are left out.
"""
from __future__ import annotations

import math
import time
from collections import deque
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np

import cameras
from grow import Growth

C0 = 0.28209479177387814                                                      # the constant part of a splat's colour
SH0_MAX, SHN_MAX = 0.5 / C0, 0.93                                             # what viewers and compact files can hold
NEEDLE = 6.0                                                                  # no splat longer than so many times its width
DEGREE = 3


def window(device):
    import torch
    g = torch.exp(-((torch.arange(11, device=device) - 5.0) ** 2) / (2 * 1.5 ** 2))
    return (g / g.sum()).expand(3, 1, 1, 11)


def likeness(x, y, pad: int = 0):
    """Two maps of how alike [1,3,H,W] pictures are: the usual SSIM, and one that measures each patch against its own
    contrast, so that faint patterns count as much as strong ones."""
    import torch.nn.functional as F
    g = window(x.device)
    blur = lambda t: F.conv2d(F.conv2d(t, g, groups=3, padding=(0, pad)), g.transpose(2, 3), groups=3, padding=(pad, 0))
    mx, my = blur(x), blur(y)
    sxx, syy, sxy = blur(x * x) - mx * mx, blur(y * y) - my * my, blur(x * y) - mx * my
    c1, c2, floor = 0.01 ** 2, 0.03 ** 2, 0.01 ** 2
    return ((2 * mx * my + c1) * (2 * sxy + c2)) / ((mx * mx + my * my + c1) * (sxx + syy + c2)), (2 * sxy + floor) / (sxx + syy + floor)


def wrongness(pred, gt):
    """How wrong the picture is at every pixel [H,W], at half the size, where the photo's noise counts for less."""
    import torch.nn.functional as F
    a, b = (F.avg_pool2d(t.permute(2, 0, 1)[None], 2, ceil_mode=True) for t in (pred, gt))
    e = 0.8 * (a - b).abs().mean(1) + 0.2 * (1 - likeness(a, b, pad=5)[0]).mean(1)
    h, w = gt.shape[:2]
    return e[0].repeat_interleave(2, 0).repeat_interleave(2, 1)[:h, :w]


def smear(grey) -> float:
    """How motion-blurred a photo is, 0 to 1: how little it changes when blurred again, in its worst direction (Crete et
    al. 2007)."""
    import cv2
    h, w = grey.shape
    g = cv2.GaussianBlur(grey[h // 8:h - h // 8, w // 8:w - w // 8].astype(np.float32), (0, 0), 0.7)
    worst = 0.0
    for axis, kernel in ((1, (11, 1)), (0, (1, 11))):
        before = np.abs(np.diff(g, axis=axis))
        after = np.abs(np.diff(cv2.blur(g, kernel), axis=axis))
        worst = max(worst, 1 - float(np.maximum(0, before - after).sum() / max(before.sum(), 1e-6)))
    return worst


def sharp_enough(smears, rel=1.15, gap=2):
    """The photos worth learning from; where the camera moved fast for a while, the best of every few, so that no side
    goes unseen."""
    s = np.asarray(smears, float)
    ok = s <= rel * np.median(s)
    i = 0
    while i < len(s):
        j = i
        while j < len(s) and not ok[j]:
            j += 1
        for a in range(i, j - gap, gap + 1):
            group = np.arange(a, min(a + gap + 1, j))
            ok[group[np.argmin(s[group])]] = True
        i = j + 1
    return np.nonzero(ok)[0]


def closeness(points, views, Ks, sizes, most=3.0):
    """How often to learn from each photo: 1 at the usual distance, up to `most` for close-ups. Only those show the finest
    detail, and the many wide shots keep smoothing it away."""
    grain = np.full(len(views), np.nan)
    for i, (V, K, (h, w)) in enumerate(zip(views, Ks, sizes)):
        x = points @ V[:3, :3].T + V[:3, 3]
        z = x[:, 2]
        with np.errstate(divide="ignore", invalid="ignore"):
            u, v = K[0, 0] * x[:, 0] / z + K[0, 2], K[1, 1] * x[:, 1] / z + K[1, 2]
            on = (z > 0) & (np.abs(u - w / 2) < w / 4) & (np.abs(v - h / 2) < h / 4)
        if on.sum() >= 20:
            grain[i] = np.percentile(z[on], 20) / K[0, 0]
    if np.isnan(grain).all():
        return np.ones(len(views))
    return np.nan_to_num(np.clip(np.nanmedian(grain) / grain, 1, most), nan=1.0)


def sky(imgs, centre, radius, n=20_000):
    """Points spread over the sky in its colour, if a few of the photos have a bright, empty strip along the top."""
    found = []
    for im in imgs:
        top = im[:max(2, im.shape[0] // 12), ::8].astype(np.float32)
        even = top.std(0).mean(1) < 6
        if even.mean() > 0.5 and top[:, even].mean() > 170:
            found.append(np.median(top[:, even].reshape(-1, 3), 0))
    if len(found) < max(3, 0.01 * len(imgs)):
        return np.zeros((0, 3)), np.zeros((0, 3), np.uint8)
    y, turn = np.linspace(-0.05, 1, n), np.arange(n) * np.pi * (3 - np.sqrt(5))
    r = np.sqrt(np.clip(1 - y ** 2, 0, None))
    return centre + radius * np.c_[np.cos(turn) * r, y, np.sin(turn) * r], np.tile(np.median(found, 0).astype(np.uint8), (n, 1))


def beginning(points, colours, size, most, device):
    import torch
    from scipy.spatial import cKDTree
    rng = np.random.default_rng(0)
    if len(points) < 1000:
        extra = (rng.random((50_000, 3)) * 2 - 1) * size
        points, colours = np.concatenate([points, extra]), np.concatenate([colours, np.full((len(extra), 3), 128, np.uint8)])
    if len(points) > most // 2:
        keep = rng.choice(len(points), most // 2, replace=False)
        points, colours = points[keep], colours[keep]
    d = np.sqrt((cKDTree(points).query(points, k=4)[0][:, 1:] ** 2).mean(1)).clip(1e-7)
    n, t = len(points), lambda a: torch.nn.Parameter(torch.tensor(np.asarray(a), dtype=torch.float32, device=device))
    return {"means": t(points), "scales": t(np.log(0.1 * d)[:, None].repeat(3, 1)), "quats": t(rng.normal(size=(n, 4))), "opacities": t(np.zeros(n)),
            "sh0": t((colours[:, None] / 255.0 - 0.5) / C0), "shN": t(np.zeros((n, (DEGREE + 1) ** 2 - 1, 3)))}


class PerPhoto:
    """Adam for a table with one row per photo, where each step concerns only one of them."""

    def __init__(self, n, size, lr, device):
        import torch
        self.x = torch.zeros(n, size, device=device)
        self.m, self.v, self.t, self.lr = torch.zeros_like(self.x), torch.zeros_like(self.x), [0] * n, lr

    def step(self, i, grad, scale):
        self.t[i] += 1
        self.m[i] = 0.9 * self.m[i] + 0.1 * grad
        self.v[i] = 0.99 * self.v[i] + 0.01 * grad ** 2
        self.x[i] -= self.lr * scale * (self.m[i] / (1 - 0.9 ** self.t[i])) / ((self.v[i] / (1 - 0.99 ** self.t[i])).sqrt() + 1e-12)


def gsplat_draw(p, colours, view, K, w, h):
    """(picture [h,w,channels], each splat's radius in pixels)"""
    import torch
    from gsplat import rasterization
    r, _, info = rasterization(p["means"], p["quats"], torch.exp(p["scales"]), torch.sigmoid(p["opacities"]), colours, view[None], K[None], w, h,
                               packed=False, rasterize_mode="antialiased", eps2d=0.3)
    return r[0], info["radii"][0].amax(-1).float()


def harmonics(degree, d, sh):
    """The colour [N,3] of splats seen along d [N,3]."""
    import torch
    x, y, z = torch.nn.functional.normalize(d, dim=1).unbind(1)
    out = C0 * sh[:, 0]
    bands = [(-0.4886025119029199 * y, 0.4886025119029199 * z, -0.4886025119029199 * x),
             (1.0925484305920792 * x * y, -1.0925484305920792 * y * z, 0.31539156525252005 * (3 * z * z - 1), -1.0925484305920792 * x * z, 0.5462742152960396 * (x * x - y * y)),
             (-0.5900435899266435 * y * (3 * x * x - y * y), 2.890611442640554 * x * y * z, -0.4570457994644658 * y * (5 * z * z - 1), 0.3731763325901154 * z * (5 * z * z - 3),
              -0.4570457994644658 * x * (5 * z * z - 1), 1.445305721320277 * z * (x * x - y * y), -0.5900435899266435 * x * (x * x - 3 * y * y))]
    k = 1
    for band in bands[:degree]:
        out = out + torch.einsum("bn,nbc->nc", torch.stack(band), sh[:, k:k + len(band)])
        k += len(band)
    return out


def write_ply(path, p):
    n = len(p["means"])
    names = ["x", "y", "z", "nx", "ny", "nz", "f_dc_0", "f_dc_1", "f_dc_2"] + [f"f_rest_{i}" for i in range(3 * p["shN"].shape[1])] + ["opacity", "scale_0", "scale_1", "scale_2", "rot_0", "rot_1", "rot_2", "rot_3"]
    head = f"ply\nformat binary_little_endian 1.0\nelement vertex {n}\n" + "".join(f"property float {x}\n" for x in names) + "end_header\n"
    with open(path, "wb") as f:
        f.write(head.encode())
        for s in range(0, n, 200_000):
            q = {k: v[s:s + 200_000].detach().cpu().numpy() for k, v in p.items()}
            m = len(q["means"])
            f.write(np.concatenate([q["means"], np.zeros((m, 3)), q["sh0"].reshape(m, 3), q["shN"].transpose(0, 2, 1).reshape(m, -1), q["opacities"].reshape(m, 1), q["scales"], q["quats"]], 1).astype("<f4").tobytes())


def load(dataset: Path, side: int):
    import cv2
    cams, photos, points, colours = cameras.read(dataset / "sparse" / "0")

    def one(name):
        im = cv2.imread(str(dataset / "images" / name), cv2.IMREAD_COLOR)
        s = min(1.0, side / max(im.shape[:2]))
        if s < 1:
            im = cv2.resize(im, (round(im.shape[1] * s), round(im.shape[0] * s)), interpolation=cv2.INTER_AREA)
        return cv2.cvtColor(im, cv2.COLOR_BGR2RGB), smear(cv2.cvtColor(im, cv2.COLOR_BGR2GRAY))
    with ThreadPoolExecutor(8) as pool:
        imgs, smears = zip(*pool.map(one, [p[0] for p in photos]))
    views, Ks = np.tile(np.eye(4), (len(photos), 1, 1)), np.zeros((len(photos), 3, 3))
    for i, (im, (_, cam, R, t)) in enumerate(zip(imgs, photos)):
        w, h, fx, fy, cx, cy = cams[cam]
        views[i, :3, :3], views[i, :3, 3] = R, t
        sx, sy = im.shape[1] / w, im.shape[0] / h
        Ks[i] = [[fx * sx, 0, cx * sx], [0, fy * sy, cy * sy], [0, 0, 1]]
    return list(imgs), np.array(smears), views, Ks, points, colours


def train(dataset: Path, out: Path, steps: int, side: int, most: int, tell=lambda *a: None, log=print, device="cuda", draw=gsplat_draw, hold=0):
    """Learns the splat and writes it to `out`. `hold`: keep every so many-th photo out and return how well the splat shows
    them, in dB."""
    import torch
    dev = torch.device(device)
    tell(0, "Loading the photos")
    imgs, smears, views, Ks, points, colours = load(dataset, side)
    sizes = [im.shape[:2] for im in imgs]
    C = -np.einsum("nji,nj->ni", views[:, :3, :3], views[:, :3, 3])
    extent = max(1e-3, 1.1 * float(np.linalg.norm(C - C.mean(0), axis=1).max()))
    held = np.arange(len(imgs))[hold // 2::hold] if hold else np.zeros(0, int)
    use = np.setdiff1d(sharp_enough(smears), held)
    often = closeness(points, views, Ks, sizes)
    if dev.type == "cuda":
        torch.backends.cuda.matmul.allow_tf32 = True
        free, total = (v / 2 ** 30 for v in torch.cuda.mem_get_info())
        most = int(min(most, max(3e5, (free - 1.5) / 2.3 * 1e6 * (1920 / max(max(s) for s in sizes)) ** 0.5)))
        # Windows moves what doesn't fit on the card to main memory, and then everything crawls: stay below that
        torch.cuda.set_per_process_memory_fraction(min(1.0, 0.97 * (free + torch.cuda.memory_reserved() / 2 ** 30) / total))
    log(f"{len(use)} of {len(imgs)} photos at up to {max(max(s) for s in sizes)} px, {len(points)} points, at most {most} splats")
    far, tint = sky(imgs, C.mean(0), 5 * extent)
    p = beginning(np.concatenate([points, far]), np.concatenate([colours, tint]), extent, most, dev)
    lrs = {"means": 1.6e-4 * extent, "scales": 5e-3, "quats": 1e-3, "opacities": 5e-2, "sh0": 2.5e-3, "shN": 2.5e-3 / 20}
    opts = {k: torch.optim.Adam([p[k]], lr=lr, eps=1e-15) for k, lr in lrs.items()}
    bright = PerPhoto(len(imgs), 6, 5e-3, dev)
    growth = Growth(most, stop=int(steps * 0.8))
    V, K = torch.tensor(views, dtype=torch.float32, device=dev), torch.tensor(Ks, dtype=torch.float32, device=dev)
    store = [torch.from_numpy(im) for im in imgs]
    if dev.type == "cuda":
        store = [t.pin_memory() for t in store]
    rng, order, recent, best, bad, skipped = np.random.default_rng(0), [], deque(maxlen=len(use)), math.inf, 0, 0
    mark, pace, warm = time.time(), None, min(1000, steps // 8)

    def colour(i, degree):
        eye = -V[i, :3, :3].T @ V[i, :3, 3]
        return harmonics(degree, p["means"] - eye, torch.cat([p["sh0"], p["shN"]], 1)) + 0.5

    for step in range(steps):
        if not order:
            order = list(rng.permutation(np.repeat(use, (often[use] + rng.random(len(use))).astype(int))))
        i = int(order.pop())
        gt = store[i].to(dev, non_blocking=True).float().div_(255)
        (h, w), fade = sizes[i], 0.01 ** (step / steps)
        opts["means"].param_groups[0]["lr"] = lrs["means"] * fade
        e = bright.x[i].clone().requires_grad_(True)
        growing = step < growth.stop
        try:
            # a fourth colour, always 0: its gradient tells how much of which pixels is each splat's doing
            blame = torch.zeros(len(p["means"]), 1, device=dev, requires_grad=True)
            got, width = draw(p, torch.cat([colour(i, min(step // warm, DEGREE)).clamp(min=0), blame], 1), V[i], K[i], w, h)
            pred = got[..., :3] * torch.exp(e[:3]) + e[3:]
            l1 = (pred - gt).abs().mean()
            ssim, faint = likeness(pred.permute(2, 0, 1)[None], gt.permute(2, 0, 1)[None])
            loss = 0.8 * l1 + 0.2 * (1 - ssim.mean()) + 0.1 * (e ** 2).mean()
            if step >= warm:
                loss = loss + 0.1 * (1 - faint.mean())
            if growing:
                loss = loss + 0.01 * torch.sigmoid(p["opacities"]).mean() + 0.01 * torch.exp(p["scales"]).mean()
                with torch.no_grad():
                    wrong = wrongness(pred, gt)
                loss = loss + (got[..., 3] * wrong).sum()
            loss.backward()
        except torch.cuda.OutOfMemoryError:
            for o in opts.values():
                o.zero_grad(set_to_none=True)
            got = pred = loss = blame = width = ssim = faint = None
            torch.cuda.empty_cache()
            skipped += 1
            if skipped > 200:
                raise cameras.Trouble("The graphics card's memory is full. Close other programs, or choose a lower quality.")
            continue
        if growing:
            growth.learn(blame.grad[:, 0], width)
        before = p["means"].detach().clone()
        for o in opts.values():
            o.step()
            o.zero_grad(set_to_none=True)
        growth.settle(p, before, opts)
        with torch.no_grad():
            p["sh0"].clamp_(-SH0_MAX, SH0_MAX)
            p["shN"].clamp_(-SHN_MAX, SHN_MAX)
            if step % 10 == 0:                                                # needles are smears from any other side
                v, k = p["scales"].sort(dim=1, descending=True)
                over = v[:, 0] - v[:, 1] > math.log(NEEDLE)
                p["scales"][over, k[over, 0]] = v[over, 1] + math.log(NEEDLE)
            if step >= warm // 2:
                bright.step(i, e.grad, fade)
                bright.x[use] -= bright.x[use].mean(0)                        # overall brightness belongs to the splats
        if step % growth.every == 0 and dev.type == "cuda":
            torch.cuda.empty_cache()                                          # growing needs big new tables in one piece
        growth.step(p, opts, step, lrs["means"] * fade)
        recent.append(l1.detach())
        if step % 100 == 99 or step == steps - 1:
            now = time.time()
            pace = (now - mark) / 100 if pace is None else 0.8 * pace + 0.2 * (now - mark) / 100
            mark, miss = now, torch.stack(list(recent)).mean().item()
            tell((step + 1) / steps * 0.98, "Training the splat", pace * (steps - step - 1) * (1.15 if growing else 1), step=step + 1, steps=steps, splats=len(p["means"]))
            if step % 500 == 499:
                log(f"step {step + 1}/{steps}: error {miss:.4f}, {len(p['means'])} splats, {skipped} steps skipped")
                best = min(best, miss)
                bad = bad + 1 if miss > 1.35 * best or not math.isfinite(miss) else 0
                if bad >= 3 or not math.isfinite(miss):
                    raise cameras.Trouble("Training went wrong and was stopped. The camera's path was probably worked out badly: film slower, with more overlap.")
    tell(0.98, "Tidying up")
    p = {k: v.detach() for k, v in p.items()}
    # what each splat adds to the photo where it shows most: many end up inside or behind something, and are only haze
    one, shown = torch.ones(len(p["means"]), 1, device=dev, requires_grad=True), torch.zeros(len(p["means"]), device=dev)
    for i in map(int, use):
        shown = torch.maximum(shown, torch.autograd.grad(draw(p, one, V[i], K[i], sizes[i][1], sizes[i][0])[0].sum(), one)[0][:, 0])
    ok = shown >= 0.1
    for v in p.values():
        ok &= torch.isfinite(v).view(len(v), -1).all(1)
    score = []
    with torch.no_grad():
        for i in map(int, held):                                              # brightness is matched first, as in training
            got = draw(p, colour(i, DEGREE).clamp(min=0), V[i], K[i], sizes[i][1], sizes[i][0])[0][..., :3]
            gt = store[i].to(dev).float() / 255
            a, b = got - got.mean((0, 1)), gt - gt.mean((0, 1))
            got = a * ((a * b).sum((0, 1)) / (a * a).sum((0, 1)).clamp(min=1e-9)) + gt.mean((0, 1))
            score.append(-10 * math.log10(max(1e-9, float(((got.clamp(0, 1) - gt) ** 2).mean()))))
    log(f"left out {int((~ok).sum())} of {len(ok)} splats that no photo shows" + (f"; {np.mean(score):.2f} dB on {len(score)} photos kept out" if score else ""))
    write_ply(out, {k: v[ok] for k, v in p.items()})
    return float(np.mean(score)) if score else None
