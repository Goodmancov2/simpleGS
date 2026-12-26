#!/bin/zsh
# Publishes the version in Info.plist as a GitHub release, which the app then finds by itself. zsh release.sh "What is new"
set -e
cd "${0:A:h}"
[[ -n "$1" ]] || { echo 'Say what is new: zsh release.sh "What is new"'; exit 1; }
plist() { /usr/libexec/PlistBuddy -c "Print :$1" Info.plist }
version=$(plist CFBundleShortVersionString) repo=$(plist UpdateRepository)
out=$(mktemp -d)
zsh app.sh "$out"
codesign --verify --strict "$out/Splat Viewer.app"
ditto -c -k --keepParent "$out/Splat Viewer.app" "$out/splat-viewer.zip"
zsh installer.sh "$out/Splat Viewer.app" "$out/Splat-Viewer.dmg"
zsh helper/mac/app.sh "$out"
codesign --verify --strict "$out/Splat Helper.app"
zsh installer.sh "$out/Splat Helper.app" "$out/Splat-Helper.dmg"
# These two are built on Windows, with helper/windows/build.cmd and with cargo build --release in windows/.
viewer=windows/Splat-Viewer-Setup.exe
python3 -B windows/sources.py --check "$viewer"
cp "$viewer" "$out/"
setup=helper/windows/Splat-Helper-Setup.exe
python3 -B helper/windows/pack.py --check "$setup"
cp "$setup" "$out/"
# No folder or user names from the computers these were built on. local.env can name more of them, in PRIVATE.
[[ -f local.env ]] && source ./local.env
python3 -B - "$out/Splat Viewer.app/Contents/MacOS/splat-viewer" "$out/Splat Helper.app/Contents/MacOS/splat-helper" "$setup" "$viewer" "$HOME" "$USER" ${=PRIVATE} <<'PY'
import sys
for f in sys.argv[1:5]:
    d = open(f, "rb").read()
    if any(n.encode(c) in d for n in sys.argv[5:] for c in ("utf-8", "utf-16-le")): sys.exit(f"Names from this computer are in {f}. Not published.")
PY
# the zip is what the app updates from, the disk image is for people.
gh release create "v$version" "$out/splat-viewer.zip" "$out/Splat-Viewer.dmg" "$out/Splat-Viewer-Setup.exe" "$out/Splat-Helper.dmg" "$out/Splat-Helper-Setup.exe" --repo "$repo" --title "Splat Viewer $version" --notes "$1"
