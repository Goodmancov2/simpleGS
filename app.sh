# app.sh FOLDER: build "Splat Viewer.app" into that folder. Needs Rust and Apple's command line tools, not Xcode.
set -e -o pipefail; cd "${0:a:h}"; [[ -f local.env ]] && source ./local.env; export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target}
# keeps this Mac's folder names out of the app (the parts are divided by \x1f, as folders may have spaces)
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=."$'\x1f'"--remap-path-prefix=$PWD=."
export MACOSX_DEPLOYMENT_TARGET=26.0
cargo build --release 2>&1 | tail -1
# The 26 kit: the interface macros of the 27 kit come only with Xcode.
swiftc -O -wmo -swift-version 5 -target arm64-apple-macosx26.0 -sdk /Library/Developer/CommandLineTools/SDKs/MacOSX26.5.sdk -module-cache-path "$CARGO_TARGET_DIR/swift-modules" \
  -import-objc-header app/engine.h app/*.swift "$CARGO_TARGET_DIR/release/libsplat_engine.a" -framework Metal -framework QuartzCore -Xlinker -dead_strip -o "$CARGO_TARGET_DIR/splat-viewer"
strip -x "$CARGO_TARGET_DIR/splat-viewer"
A="$1/Splat Viewer.app"; mkdir -p "$A/Contents/MacOS" "$A/Contents/Resources"
cp "$CARGO_TARGET_DIR/splat-viewer" "$A/Contents/MacOS/"; cp Info.plist "$A/Contents/"; cp icon.icns Assets.car "$A/Contents/Resources/"; mkdir -p "$A/Contents/Resources/maker"; cp maker/{make,cameras,helper,parent}.py "$A/Contents/Resources/maker/"; codesign --force --sign - "$A" 2>&1; du -sh "$A"
