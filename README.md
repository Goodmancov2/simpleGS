# simpleGS

Splat Viewer, a Mac app for browsing and viewing Gaussian splats. It opens `.splatscene`, `.ply`, `.spz` (v2, v3) and `.splat` files.

**[Download the installer](https://github.com/Goodmancov2/simpleGS/releases/latest/download/Splat-Viewer.dmg)**. It needs an Apple silicon Mac with macOS 26 or later.

## Install

1. Open `Splat-Viewer.dmg` and drag Splat Viewer onto Applications.
2. Open Splat Viewer from your Applications folder.
3. The app isn't notarised by Apple, so macOS stops it the first time. To allow it, go to System Settings > Privacy & Security and choose Open Anyway.

The app checks this page once a day for a new version. You can turn that off in its settings.

## The code

- `app/`: the windows, in SwiftUI with Apple's own controls (sidebar, toolbar, inspector, Liquid Glass).
- `src/`: the engine, in Rust (wgpu on Metal). It runs on its own thread; `app/engine.h` is everything that passes between the two.
- Build the app: `zsh app.sh /Applications`. It needs Rust and Apple's command line tools with the macOS 26.5 kit, not Xcode (the interface macros of the 27 kit come only with Xcode). Build files go to `target`, or to `CARGO_TARGET_DIR`.
- Test: `cargo test --release`
- Picture without a window: `"Splat Viewer.app/Contents/MacOS/splat-viewer" --picture out.png 1600 1000 file`
- Icon: `icon.py FOLDER` draws it for light and dark (numpy, opencv) and has `icon-pack.m` pack both into `Assets.car`, which macOS takes the light, dark, clear and tinted icons from. No Xcode needed
- One file per scan: `python3 pack.py SCENE_FOLDER OUT.splatscene [azimuth elevation distance light]`

A `.splatscene` is a plain zip: splat files plus `scene.json` (`parts`: file and position; `view`: where to stand). A zip of splats without `scene.json` also opens once renamed.

### Library

`Covers.swift` starts a second copy of the app (`--cover`) for each new file, one at a time and never while a splat is open. It draws the cover and 48 smaller pictures of one turn, which play as the pointer moves across. They are kept in `.covers` in the first library folder on an external disk, else in Caches. Opening views set in the app are in `~/Library/Application Support/Splat Viewer/views.json`.

### Drawing

`order.rs` sorts by depth on the processor (about 6 ms for 8.4 million); `draw.wgsl` turns each splat into a flat patch, nearest first, and skips what is behind solid places, judged from the picture before while moving. Patches go to the graphics chip 1024 at a time (a third quicker than one by one on the M4). While moving it draws 50-100% of the pixels to hold about 30 a second; when still, everything. M4, 3024 x 1890, all 8.4 million: 66 ms at full quality, about 36 ms at 65%.

Pieces of memory over 4 MB come straight from the system and go straight back (`Memory` in `lib.rs`): macOS otherwise keeps over a gigabyte after a splat is closed.

### GitHub

- Updates: the app looks once a day at the releases of `UpdateRepository` in Info.plist (public, no sign-in), checks the download's SHA-256, app name, version and signature, then swaps itself. To publish: raise `CFBundleShortVersionString`, then `zsh release.sh "What is new"`
- GitHub repositories in the sidebar list their .splatscene, .ply, .spz and .splat files, also from releases and Git LFS. Downloads go to `GitHub/owner/name` in the first library folder on an external disk

The licences of the packages it is built with are in `LICENCES.txt`.
