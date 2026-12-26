"""Puts together what build.cmd needs on a Windows computer: python3 pack.py OUT.zip
With --check SETUP.exe it says instead whether that program was built from the files as they are now."""
import io
import plistlib
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
TOP = HERE.parent.parent
XAML = ("look.xaml", "setup.xaml", "main.xaml", "row.xaml")


def packed(files, how=zipfile.ZIP_DEFLATED) -> bytes:
    """The same bytes every time for the same files."""
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", how) as z:
        for name, data in files:
            z.writestr(zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)), data, how)
    return out.getvalue()


def icon() -> bytes:
    """The pictures of icon.icns, which are PNG files, as Windows wants them."""
    d, at, found = (TOP / "icon.icns").read_bytes(), 8, {}
    while at < len(d):
        size, data = int.from_bytes(d[at + 4:at + 8], "big"), d[at + 8:at + int.from_bytes(d[at + 4:at + 8], "big")]
        if data[:4] == b"\x89PNG":
            found[int.from_bytes(data[16:20], "big")] = data
        at += size
    use = [(w, found[w]) for w in (16, 32, 64, 128, 256) if w in found]
    head, body, where = len(use).to_bytes(2, "little").join([b"\0\0\1\0", b""]), b"", 6 + 16 * len(use)
    for w, data in use:
        head += bytes([w % 256, w % 256, 0, 0, 1, 0, 32, 0]) + len(data).to_bytes(4, "little") + (where + len(body)).to_bytes(4, "little")
        body += data
    return head + body


payload = packed([("setup.ps1", (HERE / "setup.ps1").read_bytes().replace(b"\n", b"\r\n"))]
                 + [(f"maker/{f.name}", f.read_bytes()) for f in sorted((TOP / "maker").glob("*.py"))]
                 + [(n, (TOP / n).read_bytes()) for n in ("LICENSE", "THIRD-PARTY-LICENCES.txt")])
info = plistlib.loads((TOP / "Info.plist").read_bytes())
about = f'static class About {{ public const string Version = "{info["CFBundleShortVersionString"]}", Page = "https://github.com/{info["UpdateRepository"]}"; }}\n'.encode()
if __name__ == "__main__":
    if sys.argv[1] == "--check":
        exe = Path(sys.argv[2]).read_bytes()
        fine = payload in exe and all((HERE / n).read_bytes() in exe for n in XAML) and info["CFBundleShortVersionString"].encode("utf-16-le") in exe
        sys.exit(None if fine else "Splat-Helper-Setup.exe is older than its files. Build it again on Windows.")
    Path(sys.argv[1]).write_bytes(packed([("payload.zip", payload), ("icon.ico", icon()), ("About.cs", about)] + [(n, (HERE / n).read_bytes()) for n in ("SplatHelper.cs", *XAML, "app.manifest", "build.cmd")]))
