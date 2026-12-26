"""Lets Splat Viewer on another computer make splats on this one: python helper.py [--port 8771] [--folder FOLDER]

Shows this computer's address and a pairing code. Both sides sign everything they say with that code, so nobody else on
the network can use it or change what is sent. It is not encrypted: use it on a network you trust. Only computers on the
same network are answered at all, and all they can do is hand in photos and fetch the splat made from them.
"""
from __future__ import annotations

import argparse
import hashlib
import hmac
import ipaddress
import json
import os
import platform
import re
import secrets
import shutil
import socket
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from parent import listen                                                     # noqa: E402

VERSION = 1
LETTERS = "ABCDEFGHJKMNPQRSTUVWXYZ23456789"                                    # none that look alike
PHOTO = re.compile(r"\d{5}\.jpg")
JOB = re.compile(r"[0-9a-f]{16}")
BIGGEST = 60 * 2 ** 20                                                        # of one photo
TOLD = ("part", "say", "photos", "placed", "step", "steps", "splats")            # what make.py says that is worth keeping


def key_from(code: str) -> bytes:
    plain = "".join(c for c in code.upper() if c in LETTERS)
    return hashlib.pbkdf2_hmac("sha256", plain.encode(), b"simpleGS pairing 1", 200_000)


def signed(key: bytes, *parts) -> str:
    return hmac.new(key, "\n".join(map(str, parts)).encode(), hashlib.sha256).hexdigest()


def pairing(folder: Path, new=False) -> str:
    """The code, the same one every time until a new one is asked for."""
    f = folder / "pairing.txt"
    if not f.exists() or new:
        code = "-".join("".join(secrets.choice(LETTERS) for _ in range(4)) for _ in range(3))
        f.write_text(code)
        if os.name != "nt":
            f.chmod(0o600)
    return f.read_text().strip()


def addresses() -> list:
    """This computer's addresses on its own networks, the one it would use first."""
    found = []
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.connect(("192.0.2.1", 9))                                       # sends nothing; only asks which way it would go
            found.append(s.getsockname()[0])
    except OSError:
        pass
    try:
        found += socket.gethostbyname_ex(socket.gethostname())[2]
    except OSError:
        pass
    return [a for a in dict.fromkeys(found) if ipaddress.ip_address(a).is_private and not a.startswith(("127.", "169.254."))]


def card() -> str:
    try:
        out = subprocess.run(["nvidia-smi", "--query-gpu=name", "--format=csv,noheader"], capture_output=True, text=True, timeout=10).stdout
        return out.strip().splitlines()[0] if out.strip() else ""
    except (OSError, subprocess.SubprocessError):
        return ""


def awake(process):
    """The computer doesn't fall asleep by itself until this process has ended. No setting is changed."""
    if os.name == "nt":
        import ctypes
        ctypes.windll.kernel32.SetThreadExecutionState(0x80000000 | (0x00000001 if process else 0))
    elif sys.platform == "darwin" and process:
        subprocess.Popen(["/usr/bin/caffeinate", "-i", "-w", str(process.pid)])


class Jobs:
    """What has been handed in. One splat is made at a time; the others wait."""

    def __init__(self, folder: Path):
        self.folder, self.lock, self.all, self.now, self.process = folder, threading.RLock(), {}, None, None
        self.closing, self.quiet, self.book = False, False, folder / "past.json"
        folder.mkdir(parents=True, exist_ok=True)
        self.past = json.loads(self.book.read_text()) if self.book.exists() else []     # the ones that were collected, newest first
        for d in sorted(folder.iterdir(), key=lambda d: d.stat().st_mtime):
            if JOB.fullmatch(d.name) and (d / "job.json").exists():            # from before this was closed
                j = json.loads((d / "job.json").read_text())
                j["state"] = "done" if (d / "splat.ply").exists() else "waiting" if j["state"] in ("waiting", "working") else j["state"]
                self.all[d.name] = j
        threading.Thread(target=self._work, daemon=True).start()

    def keep(self, id):
        with self.lock:
            (self.folder / id / "job.json").write_text(json.dumps(self.all[id]))

    def new(self, name, quality, clips) -> str:
        id = secrets.token_hex(8)
        (self.folder / id / "photos").mkdir(parents=True)
        with self.lock:
            self.all[id] = {"name": name, "quality": quality, "clips": clips, "state": "photos", "part": 0, "say": "Receiving the photos", "made": time.time()}
        self.keep(id)
        return id

    def list(self) -> list:
        """All of them for the window of Splat Helper, the newest first."""
        with self.lock:
            return [{"id": i, "photo": str(self.folder / i / "photos" / "00000.jpg"), **{k: v for k, v in j.items() if k not in ("clips", "sha256")}}
                    for i, j in reversed(self.all.items())]

    def clear(self):
        with self.lock:
            self.past = []
            self.book.write_text("[]")

    def drop(self, id):
        with self.lock:
            j = self.all.pop(id, None)
            if j and j["state"] == "done":
                self.past = ([{k: j[k] for k in ("name", "quality", "photos", "splats", "size", "took", "ended") if k in j}] + self.past)[:50]
                self.book.write_text(json.dumps(self.past))
            if self.now == id and self.process:
                self.process.stdin.close()                                   # make.py ends itself and its tools
                try:
                    self.process.wait(10)
                except subprocess.TimeoutExpired:
                    self.process.kill()
        d = self.folder / id
        if JOB.fullmatch(id) and d.is_dir():
            shutil.rmtree(d, ignore_errors=True)

    def _work(self):
        while True:
            with self.lock:
                id = next((i for i, j in self.all.items() if j["state"] == "waiting"), None)
                if id:
                    self.now, j, d = id, self.all[id], self.folder / id
                    j.update(state="working", say="Starting", part=0, started=time.time())
                    self.keep(id)
                    cmd = [sys.executable, HERE / "make.py", d / "photos", d / "splat.ply", "--work", d / "work", "--quality", j["quality"], "--with-parent"]
                    if j["clips"]:
                        cmd += ["--clips", json.dumps(j["clips"])]
                    self.process = subprocess.Popen(list(map(str, cmd)), stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8",
                                                    creationflags=0x08000000 if os.name == "nt" else 0)
            if not id:
                time.sleep(0.5)
                continue
            awake(self.process)
            if not self.quiet:
                print(f"Making “{j['name']}”", flush=True)
            for line in self.process.stdout:
                try:
                    what = json.loads(line)
                except ValueError:
                    continue
                if "trouble" in what:
                    j.update(state="failed", say=what["trouble"])
                else:
                    j.update({k: what[k] for k in TOLD if k in what})
                    if "say" in what:
                        j["left"] = what.get("left")
            self.process.wait()
            awake(None)
            if self.closing:
                return                                                       # it goes on the next time
            with self.lock:
                if id in self.all:
                    if (d / "splat.ply").exists():
                        h = hashlib.sha256()
                        with open(d / "splat.ply", "rb") as f:
                            while b := f.read(1 << 22):
                                h.update(b)
                        j.update(state="done", part=1, say="Ready", left=None, took=round(time.time() - j["started"]), ended=time.time(), size=(d / "splat.ply").stat().st_size, sha256=h.hexdigest())
                    elif j["state"] != "failed":
                        j.update(state="failed", say="It stopped before it was finished.")
                    self.keep(id)
                    if not self.quiet:
                        print(f"“{j['name']}”: {j['say']}", flush=True)
                self.now = self.process = None


class Handler(BaseHTTPRequestHandler):
    protocol_version, server_version, sys_version = "HTTP/1.1", "simpleGS", ""
    timeout = 60

    def log_message(self, *a):
        pass

    def _answer(self, code: int, what, nonce=""):
        body = json.dumps(what).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("X-Splat-Sign", signed(self.server.key, nonce, code, hashlib.sha256(body).hexdigest()) if nonce else "")
        if code >= 400:
            self.send_header("Connection", "close")
            self.close_connection = True
        self.end_headers()
        self.wfile.write(body)

    def _checked(self, most: int):
        """(nonce, body) if the request is from a paired computer; answers and returns None otherwise."""
        try:
            when, nonce, digest, sign = self.headers.get("X-Splat", "").split(".")
            size = int(self.headers.get("Content-Length", 0))
            fresh = abs(int(when) - time.time()) < 120 and 16 <= len(nonce) <= 64
        except ValueError:
            return self._answer(401, {"error": "not paired"})
        good = signed(self.server.key, self.command, self.path, when, nonce, digest)
        if not hmac.compare_digest(good, sign) or not fresh or not self.server.once(nonce):
            return self._answer(401, {"error": "not paired"})
        if not 0 <= size <= most:
            return self._answer(413, {"error": "too big"}, nonce)
        body = self.rfile.read(size)
        if hashlib.sha256(body).hexdigest() != digest:
            return self._answer(400, {"error": "damaged on the way"}, nonce)
        return nonce, body

    def _go(self):
        if not self.server.near(self.client_address[0]):
            self.close_connection = True
            return
        jobs, parts = self.server.jobs, self.path.strip("/").split("/")
        if self.command == "GET" and self.path == "/hello":                   # all that anyone may know
            return self._answer(200, {"splat helper": VERSION, "now": int(time.time())})
        got = self._checked(BIGGEST if self.command == "PUT" else 2 ** 20)
        if not got:
            return
        nonce, body = got
        if self.command == "GET" and self.path == "/about":
            return self._answer(200, {"name": self.server.name, "card": self.server.card, "own": self.server.own, "free": shutil.disk_usage(jobs.folder).free, "busy": jobs.now is not None}, nonce)
        if self.command == "POST" and self.path == "/jobs":
            try:
                w = json.loads(body)
                name, quality = str(w["name"])[:80], w["quality"]
                clips = [[int(a), int(b)] for a, b in w.get("clips", [])][:1000]
                assert quality in ("quick", "good", "best")
            except (ValueError, KeyError, TypeError, AssertionError):
                return self._answer(400, {"error": "not understood"}, nonce)
            return self._answer(200, {"id": jobs.new(name, quality, clips)}, nonce)
        id = parts[1] if len(parts) > 1 and parts[0] == "jobs" else ""
        if not JOB.fullmatch(id) or id not in jobs.all:
            return self._answer(404, {"error": "no such splat"}, nonce)
        job, folder, rest = jobs.all[id], jobs.folder / id, parts[2:]
        if self.command == "GET" and not rest:
            return self._answer(200, {k: job[k] for k in ("state", "part", "say", "left", "size", "sha256") if job.get(k) is not None}, nonce)
        if self.command == "DELETE" and not rest:
            jobs.drop(id)
            return self._answer(200, {}, nonce)
        if self.command == "PUT" and len(rest) == 2 and rest[0] == "photos" and PHOTO.fullmatch(rest[1]) and job["state"] == "photos":
            if body[:3] != b"\xff\xd8\xff":
                return self._answer(400, {"error": "not a photo"}, nonce)
            if shutil.disk_usage(folder).free < 5 * 2 ** 30:
                return self._answer(507, {"error": "The other computer’s disk is nearly full."}, nonce)
            (folder / "photos" / rest[1]).write_bytes(body)
            job["photos"] = max(job.get("photos", 0), int(rest[1][:5]) + 1)
            return self._answer(200, {}, nonce)
        if self.command == "POST" and rest == ["start"] and job["state"] in ("photos", "failed"):
            job.update(state="waiting", say="Waiting for another splat to finish" if jobs.now else "Starting")
            jobs.keep(id)
            return self._answer(200, {}, nonce)
        if self.command == "GET" and rest == ["splat.ply"] and job["state"] == "done":
            size = job["size"]                                                # its checksum came, signed, with the state
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Length", str(size))
            self.end_headers()
            with open(folder / "splat.ply", "rb") as f:
                shutil.copyfileobj(f, self.wfile, 1 << 20)
            return
        self._answer(404, {"error": "not possible now"}, nonce)

    def _safely(self):
        try:
            self._go()
        except (ConnectionError, TimeoutError):
            self.close_connection = True
    do_GET = do_POST = do_PUT = do_DELETE = _safely


class Server(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = os.name != "nt"

    def __init__(self, address, code, folder):
        super().__init__(address, Handler)
        self.code, self.key, self.jobs, self.name = code, key_from(code), Jobs(folder / "jobs"), platform.node().split(".")[0] or "This computer"
        self.card, self._seen, self._lock = card(), {}, threading.Lock()
        from make import has_cuda
        self.own = has_cuda()                                                # whether our own trainer can run here

    def near(self, address: str) -> bool:
        a = ipaddress.ip_address(address)
        return a.is_private or a.is_loopback

    def once(self, nonce: str) -> bool:
        """True the first time a request is seen, so that a recorded one can't be sent again."""
        now = time.time()
        with self._lock:
            for n in [n for n, t in self._seen.items() if now - t > 300]:
                del self._seen[n]
            if nonce in self._seen:
                return False
            self._seen[nonce] = now
            return True


def for_window(server, port, folder):
    """Tells the program around this what goes on whenever it changes, and does what it asks for."""
    def ended():
        server.jobs.closing = True                                            # what is being made goes on the next time
        if server.jobs.process:
            server.jobs.process.stdin.close()
            time.sleep(1)
        os._exit(0)

    def said(line):
        try:
            w = json.loads(line)
        except ValueError:
            return
        if JOB.fullmatch(str(w.get("drop"))):
            server.jobs.drop(w["drop"])
        if w.get("clear"):
            server.jobs.clear()
        if w.get("new code"):
            server.code = pairing(folder, True)
            server.key = key_from(server.code)
    server.jobs.quiet = True
    listen(ended, said)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    before, looked, where = None, 0, []
    while True:
        if time.time() - looked > 5:                                          # the network may change
            looked, where = time.time(), addresses()
        now = json.dumps({"address": f"{where[0]}:{port}" if where else "", "code": server.code, "name": server.name, "card": server.card, "own": server.own,
                          "jobs": server.jobs.list(), "past": server.jobs.past})
        if now != before:
            print(now, flush=True)
            before = now
        time.sleep(0.5)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=8771)
    ap.add_argument("--folder", type=Path, default=HERE / "data")
    ap.add_argument("--new-code", action="store_true", help="forget the computers that were paired")
    ap.add_argument("--with-parent", action="store_true", help="for a window around this: talk in lines of JSON, and stop when standard input closes")
    a = ap.parse_args()
    a.folder.mkdir(parents=True, exist_ok=True)
    sys.stdout.reconfigure(errors="replace")                                  # a splat may be called something this window can't show
    code = pairing(a.folder, a.new_code)
    try:
        server = Server(("0.0.0.0", a.port), code, a.folder)
    except OSError:
        said = "Splat Helper is open already, or another program uses its place on the network."
        print(json.dumps({"trouble": said}) if a.with_parent else said, flush=True)
        return 1
    where = addresses()
    if a.with_parent:
        return for_window(server, a.port, a.folder)
    print(f"\n  Splat Helper is ready on {server.name}.\n\n  In Splat Viewer, choose New Splat > Another Computer and enter:\n\n"
          f"      Address   {where[0] if where else '(no network)'}:{a.port}\n      Code      {code}\n\n"
          f"  Trains with {'our own trainer on the ' + server.card if server.own else 'Brush' + (' on the ' + server.card if server.card else '')}."
          "\n  Keep this window open. Close it to stop.\n", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    sys.exit(main())
