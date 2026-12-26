#!/bin/zsh
# installer.sh APP OUT.dmg: a disk image with the app beside a link to Applications
set -e -o pipefail
app="$1" out="$2" name="${1:t:r}" work=$(mktemp -d)
mkdir "$work/in" "$work/at"
ditto "$app" "$work/in/${app:t}"
ln -s /Applications "$work/in/Applications"
cp "$app/Contents/Resources/icon.icns" "$work/in/.VolumeIcon.icns"
# How Finder shows the window. Written here, so that Finder itself need not be scripted.
/usr/bin/python3 - "$work/in/.DS_Store" "${app:t}" <<'PY'
import plistlib, struct, sys
u = lambda *n: struct.pack(">%dI" % len(n), *n)
def rec(file, what, kind, data): return u(len(file)) + file.encode("utf-16-be") + what + kind + data
blob = lambda d: u(len(d)) + d
plist = lambda d: blob(plistlib.dumps(d, fmt=plistlib.FMT_BINARY))
at = lambda x, y: blob(u(x, y, 0xFFFFFFFF, 0xFFFF0000))
W, H = 540, 330
recs = [
    rec(".", b"bwsp", b"blob", plist(dict(ContainerShowSidebar=False, ShowPathbar=False, ShowSidebar=False, ShowStatusBar=False, ShowTabView=False, ShowToolbar=False, WindowBounds="{{300, 300}, {%d, %d}}" % (W, H)))),
    rec(".", b"icvp", b"blob", plist(dict(viewOptionsVersion=1, backgroundType=0, backgroundColorRed=1.0, backgroundColorGreen=1.0, backgroundColorBlue=1.0, gridOffsetX=0.0, gridOffsetY=0.0, gridSpacing=100.0, arrangeBy="none", showIconPreview=True, showItemInfo=False, labelOnBottom=True, textSize=13.0, iconSize=128.0, scrollPositionX=0.0, scrollPositionY=0.0))),
    rec(".", b"vSrn", b"long", u(1)),
    rec("Applications", b"Iloc", b"blob", at(W - 150, 140)),
    rec(sys.argv[2], b"Iloc", b"blob", at(150, 140)),
]
leaf = u(0, len(recs)) + b"".join(recs)
assert len(leaf) <= 0x1000
# blocks: 0 the list of blocks, 1 the head of the tree, 2 its only leaf
root = u(3, 0) + u(0x800 | 11, 0x20 | 5, 0x1000 | 12) + bytes(4 * 253) + u(1) + b"\x04DSDB" + u(1)
for k in range(32): root += u(1, 1 << k) if 6 <= k <= 10 or 13 <= k <= 30 else u(0)
f = bytearray(4 + 0x2000)
def put(where, d): f[4 + where:4 + where + len(d)] = d
f[:4] = u(1); put(0, b"Bud1" + u(0x800, 0x800, 0x800) + u(0x100C, 0x87, 0x200B, 0))
put(0x20, u(2, 0, len(recs), 1, 0x1000)); put(0x800, root); put(0x1000, leaf)
open(sys.argv[1], "wb").write(f)
PY
hdiutil create -quiet -volname "$name" -srcfolder "$work/in" -fs HFS+ -format UDRW "$work/rw.dmg"
hdiutil attach -quiet -nobrowse -noautoopen -mountpoint "$work/at" "$work/rw.dmg"
[[ -x /usr/bin/SetFile ]] && SetFile -a C "$work/at"
for k in 1 2 3 4 5; do hdiutil detach -quiet "$work/at" && break; sleep 1; done
hdiutil convert -quiet "$work/rw.dmg" -format ULFO -ov -o "$out"
hdiutil verify -quiet "$out"
