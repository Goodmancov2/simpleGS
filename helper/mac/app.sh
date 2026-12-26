# app.sh FOLDER: build "Splat Helper.app" into that folder. Needs Apple's command line tools, not Xcode.
set -e -o pipefail; cd "${0:a:h}/../.."; [[ -f local.env ]] && source ./local.env; T=${CARGO_TARGET_DIR:-$PWD/target}; mkdir -p "$T"
swiftc -O -wmo -swift-version 5 -target arm64-apple-macosx26.0 -sdk /Library/Developer/CommandLineTools/SDKs/MacOSX26.5.sdk -module-cache-path "$T/swift-modules" helper/mac/*.swift app/Tools.swift -Xlinker -dead_strip -o "$T/splat-helper"
strip -x "$T/splat-helper"
A="$1/Splat Helper.app"; mkdir -p "$A/Contents/MacOS" "$A/Contents/Resources/maker"
cp "$T/splat-helper" "$A/Contents/MacOS/"; cp helper/mac/Info.plist "$A/Contents/"; cp icon.icns Assets.car LICENSE THIRD-PARTY-LICENCES.txt "$A/Contents/Resources/"; cp maker/{make,cameras,helper,parent}.py "$A/Contents/Resources/maker/"
# the two apps always carry the same version
for k in CFBundleShortVersionString CFBundleVersion; do plutil -replace $k -string "$(/usr/libexec/PlistBuddy -c "Print :$k" Info.plist)" "$A/Contents/Info.plist"; done
codesign --force --sign - "$A" 2>&1; du -sh "$A"
