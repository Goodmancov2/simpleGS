# simpleGS

Splat Viewer, a Mac app for viewing Gaussian splats and making them from your own videos.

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

### Make a splat from a video

Film first: walk slowly all the way round your subject, two or three times at different heights, and keep it in view. One to three minutes is plenty.

1. Click **Creator** at the top of the window.
2. Choose your video, or drop it on the window.
3. Pick a quality, and where to make it.
4. Click **Make Splat**. You can go back to Viewer while it works.

| Make it on | You need | Good for |
| --- | --- | --- |
| This Mac | About 3 GB of room | Quick and Good quality |
| Another Computer | A Windows PC or a Mac on the same network | Best quality, if it has an NVIDIA card |
| Google Colab | A Google account | Best quality without a powerful computer |

#### This Mac

Click **Install** the first time. It downloads about 200 MB: COLMAP, Brush and Python. They go in a hidden folder beside your splats if those are on an external disk, or in your Library if not. To remove them, open Settings.

#### Another Computer

On a Windows PC:

1. Download [Splat-Helper.zip](https://github.com/Goodmancov2/simpleGS/releases/latest/download/Splat-Helper.zip) and extract it to a disk with room: 12 GB with an NVIDIA card, 3 GB without.
2. Double-click **Splat Helper**. If Windows warns about it, choose More info > Run anyway.
3. The first time, wait while it downloads what it needs. If Windows then asks about the network, allow private networks.
4. It shows an address and a code. Leave the window open.

On another Mac: install Splat Viewer there, open Settings, install the tools, and turn on **Let other Macs use this one**. It shows an address and a code.

Then on your own Mac, in Creator, choose **Another Computer** and enter the address and code. You only do this once.

The helper takes work only from Macs that have the code, and only from your own network. Your photos are not encrypted on the way, so use it on a network you trust. To remove it from Windows, delete its folder.

#### Google Colab

1. In Creator, click **Install** if the tools aren't on this Mac yet, choose **Google Colab** and click **Make Splat**. Your Mac works out where the camera was, then saves a file ending in *for Colab.zip*.
2. Click **Open Notebook** and sign in to Google.
3. Choose Runtime > Change runtime type and pick a GPU. T4 is free, and faster ones use Colab units.
4. Choose Runtime > Run all, and give it the file when it asks.
5. Leave the tab open. When the splat has downloaded, click **Add Splat** in Splat Viewer.
6. In Colab, choose Runtime > Disconnect and delete runtime.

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
