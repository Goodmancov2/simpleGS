"""Put a roomsplat scene folder (manifest.json, background.spz, objects) into one .splatscene file.
   python3 pack.py SCENE_FOLDER OUT.splatscene [azimuth elevation distance light]"""
import json, sys, zipfile, os
d, out = sys.argv[1:3]; v = [float(x) for x in sys.argv[3:]] + [-22, 14, 3.9, 0][len(sys.argv) - 3:]
m = json.load(open(f"{d}/manifest.json")); o = [x for x in m["objects"] if not x.get("hidden")]; car = next((x for x in o if x.get("subject")), o[0])
c = car["center"]; view = {"middle": [c[0], c[1] - .12, c[2]], "azimuth": v[0], "elevation": v[1], "distance": v[2], "lens": 50}
if v[3]: view["light"] = v[3]
parts = [{"file": m["background"]["web"], "at": [0, 0, 0]}] + [{"file": x["web"], "at": x["center"]} for x in o] + [{"file": x["under"]["web"], "at": [0, 0, 0]} for x in o if x.get("under")]
with zipfile.ZipFile(out + ".part", "w", zipfile.ZIP_STORED) as z:
    z.writestr("scene.json", json.dumps({"version": 1, "name": os.path.basename(out).rsplit(".", 1)[0], "parts": parts, "view": view}, indent=1))
    for p in parts: z.write(f"{d}/{p['file']}", p["file"])
os.replace(out + ".part", out); print(out, os.path.getsize(out) // 1000000, "MB,", len(parts), "parts")
