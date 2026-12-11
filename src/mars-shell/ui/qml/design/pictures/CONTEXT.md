# Pictures

- `FilePicture`: a file's thumbnail, else the image itself when core says `image`, decoded
  off-thread at the cell's pixel size; else the kind's glyph; a folder row with `special` draws `Tokens.folderGlyph(special)`.
  A `large` one (Quick Look, preview, Properties) decodes the image itself even when a
  thumbnail exists: the shared cache's sizes stop at 512 px and Quick Look is wider. Rows and
  cells keep the thumbnail: decoding full images for an 18 px lead is slow and heavy.
  Cached when row-sized (scrolling back skips the decode) or `shared` (one picture another
  asks for at its size); `?modified=` on the source makes a changed file a new key. No glyph
  while a picture is loading, only when there is none or it failed (`marksMissing` false: none
  at all). A `large` one with `animated` plays an `AnimatedImage` (made only then) while it is
  on screen and `plays`.
- Decoding ahead: every `Image` decode in the UI runs on Qt's one pixmap reader thread, one at a
  time, newest first, and the unused-pixmap cache keeps only 2 MB, so a 30 MP photo takes
  0.3-0.5 s each time it is asked for. A `large` one keeps three decode slots and, once its
  file is shown, decodes `nearby` (the one before and the one after) into the free ones at the
  same size, so stepping to a neighbour only brings that slot to the front. A slot holding a
  wanted file is never reassigned (a reassigned `Image` drops its decode at once), and one still
  loading a file nobody wants any more is cleared, so a held arrow key cancels as it goes.
- A slot keeps its picture while redecoding the same file at a new size (`retainWhileLoading`:
  zoom `depth`, the pane's size settling) and is cleared before taking another file, so the
  previous file never shows under the new one's name. Until the new one is drawn a `large` one shows its thumbnail. Only the front slot decodes at `depth`
  (that many times the size, for zooming in).
- `ZoomablePicture` is `Zoomable` around a `large` `FilePicture`: the one picture every viewer
  draws (Inbox's photo viewer, the Store's screenshot viewer, Files' Quick Look, and the pane with zoom off). It fits again
  when the path changes. It decodes at the size it is drawn and at `viewerDeepest` times that only
  once zoomed in, until it shows another file: decoded deep from the start, each page of a viewer held a texture sixteen times
  what it drew. `longestDecode` bounds a side because Qt refuses an image over 256 MB, which an
  SVG scaled up for a zoom reached. A `large` raster is drawn with `Stretch` in a box of its own
  shape: with `PreserveAspectFit` Qt takes `sourceSize` as the size to cover, scaling small files
  up and long ones past the bound. An SVG keeps `PreserveAspectFit` (with `Stretch` Qt decodes it
  distorted), so its bound is the shorter side. `ownsWheel` reads the wheel itself where no `Pager` is above it
  (Quick Look): Ctrl with the wheel or two fingers zooms, two fingers alone pan once zoomed and
  otherwise pass on, so a plain scroll never zooms. `zoomedByKey` is the shared + / − / 0.

## Parallax

- `WallpaperPicture`, `RecolouredPicture` and `RecolourEffect` take an optional `DepthPose`
  (qml/design/motion): the desktop's wallpaper layer passes its `Parallax`, the overview's cards a
  pose of their own; the lock faces, Settings previews and tiles pass none, so they never load a
  depth map. `WallpaperPicture` gives each crossfade slot the map
  of the wallpaper state it shows (`depthMapSource`, set with its source, and followed while the
  topic still names the same picture). `RecolourEffect` swaps it and switches the effect on only
  while the pose is plain (MOTION.md, "Parallax").
- `pixelSize` decodes at a size in device pixels instead of the item's size times its window's
  scale. `WallpaperPicture` with an `output` takes it from `OutputPixels` (the output's pixel mode
  on `hypr.monitors`), and so do the overview's cards: one size per output for every picture of
  the desktop, so one key in Qt's pixmap cache, the desktop layer's decode taken by the lock faces
  and the cards instead of decoding the file again. A window's own scale is not used for it: a
  window made before it is mapped on its output (the overview's cards, made before the window
  moves there) has the app's scale, and Qt's rounded logical size times the scale can miss the
  mode by a pixel.
- The overview's cards are drawn at every size from the grid's to the screen's, each frame of the
  zoom, so they mipmap (`resizes`): a card drawn at a quarter of the screen samples a smaller mip
  instead of shimmering. The overview's window holds that texture (about 28 MB with mips on a
  2880x1800 screen) only while it is open: its window is destroyed on close.
- The depth map covers the whole original picture at the model's size (core/depth), squeezed if
  the picture is wider than 3.2:1. The picture's `Image` is the whole original too: with both
  sides of `sourceSize` and `PreserveAspectCrop`, Qt decodes it scaled to cover, not cropped, and
  the shader picks the middle (`cropOrigin`, `cropSize`). So one texture coordinate reads both:
  the map is sampled at the same `cropOrigin + uv * cropSize` as the picture.
- A network's join code is `ScanToJoin` (the QR under its rows and "Scan to join", `up` once
  there is a code to show, when it reveals itself in the `scroller` it sits in) and `JoinLightbox` (the code large with the name and password). The
  hotspot and a saved network's details both use them, so the two never differ.
