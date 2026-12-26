# simpleGS

Splat Viewer, a Mac app for browsing and viewing Gaussian splats.

## Installation

You need an Apple silicon Mac with macOS 26 or later.

1. **[Download Splat-Viewer.dmg](https://github.com/Goodmancov2/simpleGS/releases/latest/download/Splat-Viewer.dmg)** and open it.
2. Drag Splat Viewer onto Applications.
3. Open Splat Viewer from your Applications folder. macOS stops it the first time, because the app isn't notarised by Apple. To allow it, go to System Settings > Privacy & Security and choose Open Anyway.

## How to use it

### Add your splats

Click **Add** at the bottom of the sidebar, then choose one:

- **Folder:** shows every `.splatscene`, `.ply`, `.spz` and `.splat` file in that folder.
- **GitHub Repository:** paste a link to a public repository, then click a splat to download and open it.

To open a single file, choose File > Open.

### Browse

Move the pointer across a cover to turn the splat. Double-click a cover to open it, or select it and press Return. You can search, sort and rename from the library.

### Look around

| To | Do this |
| --- | --- |
| Look around | Drag |
| Move closer or further | Scroll or pinch |
| Slide sideways | Right-drag, or Shift-drag |
| Turn around a spot | Double-click it |
| Walk | W A S D |
| Go down or up | Q or E |
| Reset the view | R |
| Change the light | B |
| Change the lens | [ or ] |
| Try the next LUT | L |
| Go back to the library | Esc |

The toolbar has buttons to reset the view, save a picture and open the side panel. In the side panel you can set the light and lens, turn a splat the right way up, and choose the view it opens with.

### Colour with LUTs

1. Open a splat, then open the side panel and scroll to the bottom.
2. Click **LUTs** beside LUTs Folder. The folder opens in Finder.
3. Put your `.cube` files in it. Folders inside it become submenus.
4. Go back to Splat Viewer and pick one from the LUT menu, or press L to step through them. Strength sets how much of it you see.

The app remembers the LUT for each splat, and saved pictures include it. To use a different folder, open Settings with the round button at the bottom right.

### Updates

The app checks for a new version once a day and asks before installing it. To check yourself or turn this off, open Settings with the round button at the bottom right.
