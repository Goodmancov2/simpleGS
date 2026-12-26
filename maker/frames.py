"""Picks the sharpest photos out of videos. The Mac app does this itself (app/Frames.swift); this is for Windows.

Hand-held video is smeared most of the time, a few pixels at once, and nothing hurts a splat more: so every moment is
looked at, and only the best one of each short stretch is kept.

    python frames.py FOLDER --count 220 --side 1600 VIDEO...     writes 00000.jpg, 00001.jpg, ... into FOLDER
    python frames.py --look PICTURE.jpg VIDEO                   one small picture, and how long the video is
"""
import argparse
import json
import os
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import cv2
import numpy as np

from parent import listen


class Trouble(Exception):
    pass


def say(**what):
    print(json.dumps(what), flush=True)


def opened(video: Path):
    v = cv2.VideoCapture(str(video))
    rate, frames = v.get(cv2.CAP_PROP_FPS), v.get(cv2.CAP_PROP_FRAME_COUNT)
    if not v.isOpened() or not rate > 0:
        raise Trouble(f"“{video.name}” isn't a video this PC can read.")
    return v, rate, max(frames / rate, 0.0)


def gauss(s):
    r = int(np.ceil(s * 3))
    k = np.exp(-np.arange(-r, r + 1) ** 2 / (2 * s * s))
    return k / k.sum()


BLUR = gauss(0.8)
BEND, FLAT, WIDE = np.convolve(BLUR, [1, -2, 1]), np.convolve(BLUR, [1, 2, 1]), gauss(1.5)


def power(a):
    return float(cv2.norm(a, cv2.NORM_L2SQR) / a.size)


def detail(im):
    """How much fine detail there is in both directions at once (a smear either way lowers it), and the same against the
    coarse detail, which makes different views roughly comparable."""
    h, w = im.shape[:2]
    small = min(1, 1920 / max(w, h))
    g = cv2.cvtColor(im[h // 8:h // 8 + h - h // 4, w // 8:w // 8 + w - w // 4], cv2.COLOR_BGR2GRAY)
    f = cv2.resize(g, None, fx=small, fy=small, interpolation=cv2.INTER_AREA).astype(np.float32) if small < 1 else g.astype(np.float32)
    fine = (power(cv2.sepFilter2D(f, cv2.CV_32F, BEND, FLAT)) * power(cv2.sepFilter2D(f, cv2.CV_32F, FLAT, BEND))) ** 0.5
    c = cv2.resize(f, None, fx=0.25, fy=0.25, interpolation=cv2.INTER_AREA)
    return fine, fine / (power(c - cv2.sepFilter2D(c, cv2.CV_32F, WIDE, WIDE)) + 1e-3)


def write(to: Path, im, side: int):
    small = min(1, side / max(im.shape[:2]))
    if small < 1:
        im = cv2.resize(im, None, fx=small, fy=small, interpolation=cv2.INTER_AREA)
    ok, data = cv2.imencode(".jpg", im, [cv2.IMWRITE_JPEG_QUALITY, 95])      # imwrite can't handle every folder's name on Windows
    if not ok:
        raise Trouble("A photo couldn't be saved.")
    to.write_bytes(data.tobytes())


def one(video: Path, want: int, folder: Path, side: int, pool, progress):
    v, rate, seconds = opened(video)
    window = max(seconds / want, 1 / rate)
    step = max(1, int(window * rate / 30))                                    # at most 30 looks per stretch
    found, batch, best, current, n = [], [], None, 0, 0

    def score():
        nonlocal best
        for im, (m, steady) in zip(batch, pool.map(detail, batch)):
            if best is None or m > best[1]:
                best = (im, m, steady)
        batch.clear()

    def save():
        nonlocal best
        score()
        if best is not None:
            to = folder / f"part-{len(found)}.jpg"
            write(to, best[0], side)
            found.append((to, best[2]))
            best = None
    while v.grab():
        at = int(n / rate / window)
        if at > current:
            save()
            current = at
            progress(min(1, at / want))
        if n % step == 0:
            ok, im = v.retrieve()
            if ok:
                batch.append(im)
            if len(batch) == 8:
                score()
        n += 1
    save()
    v.release()
    if not found:
        raise Trouble(f"“{video.name}” has no pictures in it.")
    return found


def pick(videos, folder: Path, count: int, side: int):
    folder.mkdir(parents=True, exist_ok=True)
    lengths = []
    for f in videos:
        v, _, s = opened(f)
        v.release()
        lengths.append(s)
    total = max(sum(lengths), 0.1)
    count = min(count, max(40, int(total * 4)))
    clips, number, before = [], 0, 0.0
    with ThreadPoolExecutor(min(8, os.cpu_count() or 4)) as pool:
        for f, s in zip(videos, lengths):
            found = one(f, max(8, round(count * s / total)), folder, side, pool, lambda p: say(part=round((before + p * s) / total, 4)))
            # a fast swing of the camera smears every moment of a stretch: then even its best is no use
            middle = sorted(x[1] for x in found)[len(found) // 2]
            start = number
            for at, steady in found:
                if steady < 0.3 * middle:
                    at.unlink()
                else:
                    os.replace(at, folder / f"{number:05d}.jpg")
                    number += 1
            clips.append([start, number])
            before += s
    return clips


def look(video: Path, to: Path):
    v, _, s = opened(video)
    v.set(cv2.CAP_PROP_POS_MSEC, min(1, s / 2) * 1000)
    ok, im = v.read()
    if ok:
        write(to, im, 200)
    say(seconds=s, picture=bool(ok))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("folder", type=Path)
    ap.add_argument("videos", type=Path, nargs="+")
    ap.add_argument("--count", type=int, default=220)
    ap.add_argument("--side", type=int, default=1600)
    ap.add_argument("--look", action="store_true", help="FOLDER is a picture to write, of the one video")
    ap.add_argument("--with-parent", action="store_true", help="stop when standard input closes, so when whoever started this ends")
    a = ap.parse_args()
    if a.with_parent:
        listen(lambda: os._exit(1))
    try:
        if a.look:
            look(a.videos[0], a.folder)
        else:
            say(done=pick(a.videos, a.folder, a.count, a.side))
    except Trouble as e:
        say(trouble=str(e))
        return 1
    except Exception as e:
        say(trouble=f"Something went wrong: {str(e)[:300]}")
        return 1


if __name__ == "__main__":
    sys.exit(main())
