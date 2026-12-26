"""Writes the list of open-source packages into THIRD-PARTY-LICENCES.txt: python3 licences.py. What stands above the list stays."""
import json
import re
import subprocess
from pathlib import Path

TOP = Path(__file__).resolve().parent
OUT = TOP / "THIRD-PARTY-LICENCES.txt"
START = "Splat Viewer is built with these open-source packages.\n"


def used(folder: Path, system: str):
    """Everything that ends up in the program, so nothing that only builds or tests it."""
    m = json.loads(subprocess.run(["cargo", "metadata", "--offline", "--format-version", "1", "--filter-platform", system], cwd=folder, capture_output=True, check=True).stdout)
    nodes, all_ = {n["id"]: n for n in m["resolve"]["nodes"]}, {p["id"]: p for p in m["packages"]}
    todo, seen = [m["resolve"]["root"]], set()
    while todo:
        n = todo.pop()
        if n not in seen:
            seen.add(n)
            todo += [d["pkg"] for d in nodes[n]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    return [all_[i] for i in seen if all_[i]["source"]]


packages = {(p["name"], p["version"]): p for p in used(TOP, "aarch64-apple-darwin") + used(TOP / "windows", "x86_64-pc-windows-gnu")}
names = {}
for (name, version), p in sorted(packages.items()):
    for f in sorted(Path(p["manifest_path"]).parent.rglob("*")):
        if re.match(r"(licen[cs]e|copying|notice|unlicense)", f.name, re.I) and f.is_file() and f.suffix.lower() not in (".rs", ".py", ".toml", ".json"):
            text = f.read_text("utf-8", "replace").replace("\r\n", "\n").strip()
            if len(text) > 100:
                names.setdefault(" ".join(text.split()), (text, []))[1].append(f"{name} {version}")
have = {n for _, w in names.values() for n in w}
none = [f"{n} {v}" for n, v in packages if f"{n} {v}" not in have]
print(len(packages), "packages,", len(names), "texts, without a text of their own:", *none)
head = OUT.read_text().split(START)[0]
line = "\n" + "-" * 70 + "\n"
OUT.write_text(head + START + "\n" + "".join(f"{n} {v}: {p['license'] or 'see below'}\n" for (n, v), p in sorted(packages.items()))
               + "".join(f"{line}{', '.join(dict.fromkeys(who))}\n\n{text}\n" for text, who in sorted(names.values(), key=lambda x: x[1][0])))
