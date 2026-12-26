"""python3 sources.py --check PROGRAM.exe: whether it was built from the files as they are now (see sources() in build.rs)."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
files = [(f"{d}/{f.name}", f) for d in ("src", "../src", "../maker") for f in (HERE / d).iterdir() if f.suffix in (".rs", ".py", ".wgsl")]
files += [(f, HERE / f) for f in ("build.rs", "Cargo.toml", "Cargo.lock", "app.manifest", "icon.png", "../Cargo.toml", "../Info.plist", "../helper/windows/setup.ps1")]
n = 0xCBF29CE484222325
for name, f in sorted(files):
    for b in name.encode() + f.read_bytes():
        n = (n ^ b) * 0x100000001B3 & 0xFFFFFFFFFFFFFFFF
if len(sys.argv) == 3 and f"sources {n:016x}".encode("utf-16-le") in Path(sys.argv[2]).read_bytes():
    sys.exit()
sys.exit(f"The Windows app is older than its files (sources {n:016x}). Build it again on Windows.")
