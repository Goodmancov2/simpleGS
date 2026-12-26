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
if strings -a "$out/Splat Viewer.app/Contents/MacOS/splat-viewer" | grep -F -e "$HOME" -e "$USER"; then echo "Folder names from this Mac are in the app. Not published."; exit 1; fi
ditto -c -k --keepParent "$out/Splat Viewer.app" "$out/splat-viewer.zip"
zsh installer.sh "$out/Splat Viewer.app" "$out/Splat-Viewer.dmg"
mkdir -p "$out/Splat Helper/files/maker"
cp "windows/Splat Helper.cmd" "$out/Splat Helper/"; cp windows/setup.ps1 "$out/Splat Helper/files/"; cp maker/*.py "$out/Splat Helper/files/maker/"; cp LICENSE THIRD-PARTY-LICENCES.txt "$out/Splat Helper/files/"
(cd "$out" && zip -qr -X Splat-Helper.zip "Splat Helper")
# the zip is what the app updates from, the disk image is for people.
gh release create "v$version" "$out/splat-viewer.zip" "$out/Splat-Viewer.dmg" "$out/Splat-Helper.zip" --repo "$repo" --title "Splat Viewer $version" --notes "$1"
