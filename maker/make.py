"""Makes a splat from photos: python make.py PHOTOS OUT.ply --work FOLDER [--quality quick|good|best]

Says how it is going on standard output, one line of JSON at a time: {"part": 0..1, "say": "...", "left": seconds} and at
the end {"done": "OUT.ply"} or {"trouble": "..."}. Now and then it adds photos, placed, step, steps and splats. Everything the tools say goes to FOLDER/log.txt.
Every step that is finished is kept in FOLDER, so a run that was stopped goes on from there.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import sys
import threading
import time
import traceback
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import cameras                                                                # noqa: E402
from cameras import Trouble, run                                              # noqa: E402
from parent import listen                                                     # noqa: E402

QUALITY = {"quick": dict(steps=7_000, side=1280, most=600_000), "good": dict(steps=20_000, side=1600, most=1_500_000),
           "best": dict(steps=30_000, side=1920, most=3_000_000)}


def tool(name: str) -> str | None:
    """A program next to this folder, in tools/, or one that is installed already."""
    exe = name + (".exe" if os.name == "nt" else "")
    for d in (os.environ.get("SPLAT_TOOLS"), Path(__file__).resolve().parent / "tools"):
        if d and Path(d).is_dir():
            for f in sorted(Path(d).rglob(exe)):
                if f.is_file():
                    return str(f)
    return shutil.which(name)


def has_cuda() -> bool:
    try:
        import gsplat                                                         # noqa: F401
        import torch
        return torch.cuda.is_available()
    except Exception:
        return False


def count(ply: Path) -> int:
    """How many splats are in the file."""
    with open(ply, "rb") as f:
        m = re.search(rb"element vertex (\d+)", f.read(4096))
    return int(m[1]) if m else 0


def brush(dataset: Path, work: Path, out: Path, steps: int, side: int, most: int, tell, log):
    """Trains with Brush, which runs on nearly any graphics card."""
    exe = tool("brush_app")
    if not exe:
        raise Trouble("Brush isn't installed here. Follow the setup steps again.")
    part = work / "trained"
    shutil.rmtree(part, ignore_errors=True)
    part.mkdir()
    # Brush draws its progress for people only. The splat so far, asked for now and then, says how far it is.
    every, over = max(50, steps // 40), threading.Event()

    def newest():
        found = sorted((int(m[1]), f) for f in part.glob("s*.ply") if (m := re.fullmatch(r"s0*(\d+)\.ply", f.name)))
        for _, f in found[:-1]:
            f.unlink(missing_ok=True)
        return found[-1] if found else (0, None)

    def watch():
        marks = [(0, time.time())]
        while not over.wait(1):
            n, f = newest()
            if n > marks[-1][0]:
                marks = (marks + [(n, time.time())])[-6:]
                (n0, t0), (n1, t1) = marks[0], marks[-1]
                tell(n / steps, "Training the splat", (t1 - t0) / (n1 - n0) * (steps - n), step=n, steps=steps, splats=count(f))
    threading.Thread(target=watch, daemon=True).start()
    try:
        run([exe, dataset, "--total-steps", steps, "--max-resolution", side, "--max-splats", most, "--growth-stop-iter", steps // 2,
             "--export-every", every, "--eval-every", steps * 2, "--export-path", part, "--export-name", "s{iter}.ply"], log)
    finally:
        over.set()
    n, made = newest()
    if n < steps:
        raise RuntimeError("Brush ended without a splat")
    shutil.move(str(made), str(out))


def with_view(ply: Path, dataset: Path):
    """Notes in the file where one of its photos was taken from, for Splat Viewer to open it there."""
    view = cameras.opening(dataset / "sparse" / "0")
    with open(ply, "rb") as f:
        head = b""
        while not head.endswith(b"end_header\n") and len(head) < 65536:
            head += f.readline()
        new = ply.with_name(ply.name + ".new")
        with open(new, "wb") as o:
            o.write(head.replace(b"element vertex", b"comment view " + json.dumps(view).encode() + b"\nelement vertex", 1))
            shutil.copyfileobj(f, o, 1 << 22)
    os.replace(new, ply)


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("photos", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--work", type=Path, required=True)
    ap.add_argument("--quality", choices=QUALITY, default="good")
    ap.add_argument("--clips", type=json.loads, default=None, help="[[first, end], …]: which photos belong to one video")
    ap.add_argument("--only-cameras", action="store_true", help="stop when the cameras are solved")
    ap.add_argument("--with-parent", action="store_true", help="stop when standard input closes, so when whoever started this ends")
    a = ap.parse_args(argv)
    a.work.mkdir(parents=True, exist_ok=True)
    if a.with_parent:
        listen(stop)
    book, lock, said = open(a.work / "log.txt", "a", encoding="utf-8"), threading.Lock(), [0.0, "", 0.0]

    def say(**what):
        with lock:
            print(json.dumps(what), flush=True)

    def log(s):
        with lock:
            book.write(s + "\n")
            book.flush()
    share = 1.0 if a.only_cameras else 0.3

    def tell(part, text, left=None, **more):
        now = time.time()
        if text != said[1] or now - said[2] > 1:
            said[:] = [part, text, now]
            say(part=round(part, 4), say=text, **({"left": round(left)} if left is not None else {}), **more)
    try:
        colmap = tool("colmap")
        if (a.photos / "sparse" / "0" / "images.txt").exists():               # the cameras were solved elsewhere
            dataset, share = a.photos, 0.0
        else:
            if not colmap:
                raise Trouble("COLMAP isn't installed here. Follow the setup steps again.")
            names = sorted(p.name for p in a.photos.glob("*.jpg"))
            clips = [names[s:e] for s, e in a.clips] if a.clips else None
            placed = cameras.solve(a.photos, a.work, colmap, [c for c in clips if c] if clips else None, lambda p, s: tell(p * share, s), log)
            say(photos=len(names), placed=placed)
            dataset = a.work / "dataset"
        if a.only_cameras:
            return say(done=str(dataset))
        a.out.parent.mkdir(parents=True, exist_ok=True)
        part = a.out.with_name(a.out.name + ".part")
        rest = lambda p, s, left=None, **more: tell(share + (1 - share) * p, s, left, **more)
        rest(0, "Getting ready to train")
        if has_cuda():
            import train
            train.train(dataset, part, tell=rest, log=log, **QUALITY[a.quality])
        else:
            brush(dataset, a.work, part, tell=rest, log=log, **QUALITY[a.quality])
        n = count(part)
        with_view(part, dataset)
        os.replace(part, a.out)
        say(done=str(a.out), splats=n)
    except Trouble as e:
        log(f"TROUBLE {e}")
        say(trouble=str(e))
        return 1
    except Exception as e:
        log(traceback.format_exc())
        say(trouble=f"Something went wrong: {str(e)[:300]}")
        return 1


def stop():
    """Ends this and every tool it started."""
    if os.name == "nt":
        import subprocess
        subprocess.run(["taskkill", "/F", "/T", "/PID", str(os.getpid())], **cameras.NO_WINDOW)
    else:
        import signal
        os.killpg(0, signal.SIGKILL) if os.getpgrp() == os.getpid() else (cameras.kill_all(), os._exit(1))


if __name__ == "__main__":
    sys.exit(main())
