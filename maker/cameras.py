"""Works out where each photo was taken from, with COLMAP: photos/ in, dataset/ (images and sparse) out.

- Photos of one clip share one camera with a single lens term. More terms can bend a whole walk-round to soak up small
  errors.
- Each photo is matched with its neighbours, and every few with every other, which ties laps together. Matching all with
  all pairs look-alikes, such as the four wheels of a car, and folds the scene.
- Features are looked for in brightened copies when the photos are dark; the photos themselves stay as they are.
"""
from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from itertools import combinations
from pathlib import Path

NO_WINDOW = {"creationflags": 0x08000000} if os.name == "nt" else {}         # Windows: no black window for every step


class Trouble(Exception):
    """Something the person can do something about; the text is shown to them as it is."""


RUNNING = set()


def kill_all():
    for p in list(RUNNING):
        p.kill()


def run(cmd, log, line=lambda s: None):
    """Runs a tool, hands its output on line by line, and says what went wrong if it fails."""
    log("$ " + " ".join(map(str, cmd)))
    p = subprocess.Popen([str(c) for c in cmd], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                         text=True, encoding="utf-8", errors="replace", **NO_WINDOW)
    last = []
    RUNNING.add(p)
    try:
        for s in p.stdout:
            s = s.rstrip()
            log(s)
            last = (last + [s])[-12:]
            line(s)
    finally:
        RUNNING.discard(p)
        if sys.exc_info()[0]:
            p.kill()
    if p.wait():
        raise RuntimeError(f"{Path(str(cmd[0])).name} {cmd[1] if len(cmd) > 1 else ''} stopped with {p.returncode}: " + " / ".join(last[-4:]))


def pairs(clips, near=(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 14, 20), anchors=220):
    out = set()
    for names in clips:
        for a in range(len(names)):
            out.update((names[a], names[a + d]) for d in near if a + d < len(names))
    every = [n for names in clips for n in names]
    out.update(combinations(every[::max(4, -(-len(every) // anchors))], 2))
    return sorted(out)


def brightened(photos: Path, out: Path, names, dark=70) -> Path:
    import cv2
    import numpy as np
    some = names[::max(1, len(names) // 40)]
    if np.median([np.median(cv2.imread(str(photos / n), 0)) for n in some]) >= dark:
        return photos
    out.mkdir(parents=True, exist_ok=True)

    def one(n):
        g = (255 * (cv2.imread(str(photos / n), 0) / 255.0) ** 0.6).astype(np.uint8)
        cv2.imwrite(str(out / n), cv2.createCLAHE(3.0, (12, 8)).apply(g), [cv2.IMWRITE_JPEG_QUALITY, 95])
    with ThreadPoolExecutor(4) as pool:
        list(pool.map(one, names))
    return out


# ---------------------------------------------------------------- the solved cameras, as COLMAP's text files

def matrix(q):
    import numpy as np
    w, x, y, z = q / np.linalg.norm(q)
    return np.array([[1 - 2 * (y * y + z * z), 2 * (x * y - w * z), 2 * (x * z + w * y)],
                     [2 * (x * y + w * z), 1 - 2 * (x * x + z * z), 2 * (y * z - w * x)],
                     [2 * (x * z - w * y), 2 * (y * z + w * x), 1 - 2 * (x * x + y * y)]])


def quaternion(m):
    import numpy as np
    K = np.array([[m[0, 0] - m[1, 1] - m[2, 2], 0, 0, 0], [m[0, 1] + m[1, 0], m[1, 1] - m[0, 0] - m[2, 2], 0, 0],
                  [m[0, 2] + m[2, 0], m[1, 2] + m[2, 1], m[2, 2] - m[0, 0] - m[1, 1], 0],
                  [m[2, 1] - m[1, 2], m[0, 2] - m[2, 0], m[1, 0] - m[0, 1], m[0, 0] + m[1, 1] + m[2, 2]]])
    q = np.linalg.eigh(K)[1][[3, 0, 1, 2], 3]                                # the lower half is enough for eigh
    return -q if q[0] < 0 else q


def read(folder: Path):
    """cameras {id: (width, height, fx, fy, cx, cy)}, photos [(name, camera, R, t)] with x_camera = R x + t, points [P,3], colours [P,3]"""
    import numpy as np
    rows = lambda name: [l.rstrip("\n") for l in open(folder / name, encoding="utf-8") if not l.startswith("#")]
    cams, photos, xyz, rgb = {}, [], [], []
    for l in rows("cameras.txt"):
        if e := l.split():
            v = [float(x) for x in e[4:]]
            cams[int(e[0])] = (int(e[2]), int(e[3]), *(v[:4] if e[1] == "PINHOLE" else (v[0], v[0], v[1], v[2])))
    lines = rows("images.txt")
    i = 0
    while i < len(lines):                                                    # two lines each; the second may be empty
        if e := lines[i].split():
            photos.append((" ".join(e[9:]), int(e[8]), matrix(np.array(e[1:5], float)), np.array(e[5:8], float)))
            i += 1
        i += 1
    for l in rows("points3D.txt"):
        if e := l.split():
            xyz.append([float(v) for v in e[1:4]])
            rgb.append([int(v) for v in e[4:7]])
    return cams, sorted(photos, key=lambda p: p[0]), np.array(xyz, float).reshape(-1, 3), np.array(rgb, np.uint8).reshape(-1, 3)


def write(folder: Path, cams, photos, xyz, rgb):
    folder.mkdir(parents=True, exist_ok=True)
    with open(folder / "cameras.txt", "w") as f:
        f.writelines(f"{k} PINHOLE {w} {h} {fx!r} {fy!r} {cx!r} {cy!r}\n" for k, (w, h, fx, fy, cx, cy) in cams.items())
    with open(folder / "images.txt", "w", encoding="utf-8") as f:
        for n, (name, cam, R, t) in enumerate(photos, 1):
            f.write(f"{n} " + " ".join(f"{v:.12g}" for v in (*quaternion(R), *t)) + f" {cam} {name}\n\n")
    with open(folder / "points3D.txt", "w") as f:
        f.writelines(f"{n} {x:.7g} {y:.7g} {z:.7g} {r} {g} {b} 0\n" for n, ((x, y, z), (r, g, b)) in enumerate(zip(xyz, rgb), 1))


def focus(R, C):
    """The point the cameras look at together, and how far their lines of sight typically miss it, in degrees."""
    import numpy as np
    d = R[:, 2]
    P = np.eye(3)[None] - d[:, :, None] * d[:, None]
    at = np.linalg.lstsq(P.sum(0), (P @ C[:, :, None]).sum(0)[:, 0], rcond=None)[0]
    to = at - C
    miss = np.degrees(np.arccos(np.clip((to * d).sum(1) / np.linalg.norm(to, axis=1).clip(1e-9), -1, 1)))
    return at, float(np.median(miss))


def opening(folder: Path) -> dict:
    """A photo that shows the whole subject, taken from further away than most: a fair first view of the splat."""
    import numpy as np
    cams, photos, _, _ = read(folder)
    C = np.stack([-R.T @ t for _, _, R, t in photos])
    ahead = np.stack([R[2] for _, _, R, _ in photos])
    far = np.linalg.norm(C, axis=1)
    beside = np.linalg.norm(C - (C * ahead).sum(1)[:, None] * ahead, axis=1) / np.maximum(far, 1e-6)
    lo, hi = np.percentile(far, [70, 95])
    k = min((i for i in range(len(C)) if lo <= far[i] <= hi), key=lambda i: beside[i], default=0)
    cam, d = cams[photos[k][1]], ahead[k]
    away = float(-(C[k] @ d))
    away = away if away > 0.3 else 1.0
    return dict(middle=[round(float(v), 4) for v in C[k] + d * away], azimuth=round(float(np.degrees(np.arctan2(-d[2], -d[0]))), 2),
                elevation=round(float(np.degrees(np.arcsin(np.clip(-d[1], -1, 1)))), 2), distance=round(away, 4),
                lens=round(min(50.0, max(18.0, 36 * cam[2] / max(cam[0], cam[1]))), 1), up=0)


def level(cams, photos, xyz, rgb):
    """Turned upright (+y is up), the middle of the scene at 0, and the cameras about one unit from what they look at:
    COLMAP's own scale is arbitrary, and trainers behave only in a scene of about that size."""
    import numpy as np
    R, t = np.stack([p[2] for p in photos]), np.stack([p[3] for p in photos])
    C = -np.einsum("nji,nj->ni", R, t)
    far = np.linalg.norm(C - np.median(C, 0), axis=1)                        # a camera thrown far off spoils everything
    ok = far <= 20 * max(np.median(far), 1e-9)
    photos, R, C = [p for p, k in zip(photos, ok) if k], R[ok], C[ok]
    up = -R[:, 1].mean(0)
    up /= np.linalg.norm(up)
    v, c = np.cross(up, [0, 1, 0]), up[1]
    x = np.array([[0, -v[2], v[1]], [v[2], 0, -v[0]], [-v[1], v[0], 0]])
    A = np.eye(3) + x + x @ x / (1 + c) if c > -0.999 else np.diag([1.0, -1, -1])
    at, miss = focus(R, C)
    middle = at if miss < 30 else np.median(C, 0)
    size = float(np.median(np.linalg.norm(C - middle, axis=1))) or 1.0
    new = []
    for (name, cam, _, _), r, c in zip(photos, R, C):
        r = r @ A.T
        new.append((name, cam, r, -r @ (A @ (c - middle) / size)))
    return cams, new, (xyz - middle) @ A.T / size, rgb


def straighten(photos: Path, model: Path, out: Path, work: Path, colmap: str, log):
    """Photos without the bend of the lens, and their cameras turned upright."""
    shutil.rmtree(out, ignore_errors=True)
    run([colmap, "image_undistorter", "--image_path", photos, "--input_path", model, "--output_path", out, "--output_type", "COLMAP"], log)
    text = work / "text"
    shutil.rmtree(text, ignore_errors=True)
    text.mkdir()
    run([colmap, "model_converter", "--input_path", out / "sparse", "--output_path", text, "--output_type", "TXT"], log)
    shutil.rmtree(out / "sparse")
    for f in list(out.iterdir()):                                            # what other tools would want
        if f.name != "images":
            shutil.rmtree(f) if f.is_dir() else f.unlink()
    write(out / "sparse" / "0", *level(*read(text)))


def solve(photos: Path, work: Path, colmap: str, clips=None, tell=lambda part, say: None, log=print) -> int:
    """Fills work/dataset and returns how many photos found their place."""
    out = work / "dataset"
    done = work / "dataset.ok"
    if done.exists():
        return int(done.read_text())
    names = sorted(p.name for p in photos.glob("*.jpg"))
    if len(names) < 12:
        raise Trouble("There are too few photos for a splat. Film for longer, or choose more photos.")
    clips = clips or [names]
    db, sparse = work / "cameras.db", work / "sparse"
    for f in work.glob("cameras.db*"):
        f.unlink()
    for d in (sparse, out, work / "bright"):
        shutil.rmtree(d, ignore_errors=True)
    sparse.mkdir(parents=True)
    n = len(names)
    gpu = int("with CUDA" in subprocess.run([colmap, "help"], capture_output=True, text=True, **NO_WINDOW).stdout)
    look = brightened(photos, work / "bright", names)

    got = [0]

    def count(pattern, a, b, total, say):
        def line(s):
            if re.search(pattern, s):
                got[0] += 1
                tell(a + (b - a) * min(1, max(0, got[0]) / max(1, total)), say)
        return line
    for k, clip in enumerate(clips):
        lst = work / f"clip{k}.txt"
        lst.write_text("\n".join(clip))
        run([colmap, "feature_extractor", "--database_path", db, "--image_path", look, "--image_list_path", lst,
             "--ImageReader.single_camera", 1, "--ImageReader.camera_model", "SIMPLE_RADIAL", "--FeatureExtraction.use_gpu", gpu,
             "--SiftExtraction.max_num_features", 8192, "--SiftExtraction.peak_threshold", 0.004],
            log, count(r"Processed file", 0, 0.25, n, "Looking for details in the photos"))
    todo = pairs(clips)
    (work / "pairs.txt").write_text("\n".join(f"{a} {b}" for a, b in todo))
    got[0] = -1                                                              # each block is announced before it is done
    run([colmap, "matches_importer", "--database_path", db, "--match_list_path", work / "pairs.txt", "--match_type", "pairs",
         "--FeatureMatching.use_gpu", gpu], log, count(r"(?i)(matching|processing) block|matching image", 0.25, 0.6, -(-len(todo) // 1225), "Finding the same details in other photos"))
    got[0] = 0
    try:
        run([colmap, "mapper", "--database_path", db, "--image_path", photos, "--output_path", sparse], log,
            count(r"Registering (image|frame) #", 0.6, 0.97, n, "Working out where the camera was"))
    except RuntimeError as e:                                                 # so it ends when no two photos match
        log(str(e))
    models = [d for d in sparse.iterdir() if (d / "images.bin").exists()]
    if not models:
        raise Trouble("The camera's path couldn't be worked out. Film slower, with more of the same things in view from one moment to the next.")
    best = max(models, key=lambda d: (d / "images.bin").stat().st_size)
    tell(0.97, "Straightening the photos")
    straighten(photos, best, out, work, colmap, log)
    placed = len(list((out / "images").glob("*.jpg")))
    shutil.rmtree(work / "bright", ignore_errors=True)
    done.write_text(str(placed))
    log(f"{placed} of {n} photos found their place")
    if placed < max(12, n // 4):
        done.unlink()
        raise Trouble(f"Only {placed} of {n} photos found their place. Film slower, with more of the same things in view from one moment to the next.")
    return placed
