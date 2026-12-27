# simpleGS

![A splat of a lighthouse open in Splat Viewer](docs/viewer.png)

Splat Viewer, an app for Mac and Windows. It shows Gaussian splats and makes them from your own videos.

## Installation

### Mac

You need an Apple silicon Mac with macOS 26 or later.

1. **[Download Splat-Viewer.dmg](https://github.com/Goodmancov2/simpleGS/releases/latest/download/Splat-Viewer.dmg)** and open it.
2. Drag Splat Viewer onto Applications.
3. Open Splat Viewer from your Applications folder. macOS stops it the first time, because the app isn't notarised by Apple. To allow it, go to System Settings > Privacy & Security and choose Open Anyway.

### Windows

You need Windows 10 or 11, 64-bit.

1. **[Download Splat-Viewer-Setup.exe](https://github.com/Goodmancov2/simpleGS/releases/latest/download/Splat-Viewer-Setup.exe)** and open it. If Windows warns about it, choose More info > Run anyway. It isn't signed.
2. Click **Install**. Splat Viewer opens, and is in the Start menu from then on.

To remove it, go to Settings > Apps > Installed apps. Your splats and videos stay.

## How to use it

### Add your splats

Click **Add** at the bottom of the sidebar, then choose one:

- **Folder:** shows every `.splatscene`, `.ply`, `.spz` and `.splat` file in that folder.
- **GitHub Repository:** paste a link to a public repository, then click a splat to download and open it.

To open a single file, drop it on the window, or press ⌘O on a Mac and Ctrl+O on Windows.

### Browse

![The library, with a cover for each splat](docs/library.png)

Move the pointer across a cover to turn the splat. Double-click a cover to open it, or select it and press Return. You can search, sort and rename from the library.

### Make a splat from a video

![Creator, with a video chosen and Good quality picked](docs/creator.png)

Film first: walk slowly all the way round your subject, two or three times at different heights, and keep it in view. One to three minutes is plenty.

1. Click **Creator** at the top of the window.
2. Choose your video, or drop it on the window.
3. Pick a quality, and where to make it.
4. Click **Make Splat**. You can go back to Viewer while it works.

| Make it on | You need | Good for |
| --- | --- | --- |
| This Mac or This PC | About 3 GB of room, or 15 GB on a PC with an NVIDIA card | Quick and Good quality. Best too, with an NVIDIA card |
| Another Computer | A Windows PC or a Mac on the same network | Best quality, if it has an NVIDIA card |
| Google Colab | A Google account | Best quality without a powerful computer |

#### This Mac or This PC

Click **Install** the first time.

- **Mac:** it downloads about 200 MB: COLMAP, Brush and Python. They go in a hidden folder beside your splats if those are on an external disk, or in your Library if not.
- **Windows:** with an NVIDIA card it downloads about 4 GB: COLMAP, PyTorch, gsplat and Python. Without one it's much less, and uses Brush. Choose Use another disk to keep them somewhere else.

To remove them, open Settings.

#### Another Computer

Install **Splat Helper** on the computer that should do the work.

On a Windows PC:

1. Download [Splat-Helper-Setup.exe](https://github.com/Goodmancov2/simpleGS/releases/latest/download/Splat-Helper-Setup.exe) and open it. If Windows warns about it, choose More info > Run anyway. It isn't signed.
2. Choose where to install it, then click **Install**. It needs 15 GB with an NVIDIA card, 3 GB without, and downloads about 4 GB.
3. If Windows asks about the network, choose Allow.

On another Mac with Apple silicon and macOS 26:

1. Download [Splat-Helper.dmg](https://github.com/Goodmancov2/simpleGS/releases/latest/download/Splat-Helper.dmg), open it and drag Splat Helper onto Applications.
2. Open it. macOS stops it the first time: go to System Settings > Privacy & Security and choose Open Anyway.
3. Choose where to keep its files, then click **Install**.

Splat Helper shows an address and a code. On your own computer, in Creator, choose **Another Computer** and enter them. You only do this once. If macOS asks whether Splat Viewer may find devices on your local network, choose Allow.

Keep Splat Helper open while it works. It shows each splat's progress, the time left, its photos and how many splats it has so far, and lists the ones you have collected.

It takes work only from computers that have the code, and only from your own network. Your photos are not encrypted on the way, so use it on a network you trust.

To remove it:

- **Windows:** click **Uninstall** in Splat Helper, or go to Settings > Apps > Installed apps.
- **Mac:** choose Splat Helper > Remove Splat Helper.

#### Google Colab

1. In Creator, click **Install** if the tools aren't on your computer yet, choose **Google Colab** and click **Make Splat**. Your computer works out where the camera was, then saves a file ending in *for Colab.zip*.
2. Click **Open Notebook** and sign in to Google.
3. Choose Runtime > Change runtime type and pick a GPU. T4 is free, and faster ones use Colab units.
4. Choose Runtime > Run all. Google says that it didn't write this notebook: choose Run anyway. Give it the file when it asks. The first run spends about 15 minutes setting up.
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
| Full screen | fn-F on a Mac, F11 on Windows |

The toolbar has buttons to reset the view, save a picture and open the side panel. In the side panel you can set the light and lens, turn a splat the right way up, and choose the view it opens with.

![A splat of a mountain lake with the side panel open](docs/side-panel.png)

### Colour with LUTs

1. Open a splat, then open the side panel and scroll to the bottom.
2. Click **LUTs** beside LUTs Folder. The folder opens.
3. Put your `.cube` files in it. Folders inside it become submenus.
4. Go back to Splat Viewer and pick one from the LUT menu, or press L to step through them. Strength sets how much of it you see.

The app remembers the LUT for each splat, and saved pictures include it. To use a different folder, open Settings with the round button at the bottom right.

### Updates

The app checks for a new version once a day and asks before installing it. To check yourself or turn this off, open Settings with the round button at the bottom right.
