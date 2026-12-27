# src/design

Painted items and the singletons QML styles itself with.

## Parts

- `OsdIcon` (osdicon.cpp): the OSD pill's icon, 22 px. Paths copy
  cairo's: `cairoArc` reproduces cairo_arc (radians, clockwise on screen, a line to the start
  when the path has a current point). The slash cuts a gap through the icon, so everything is
  drawn into a layer of its own first.
- `Arc`: the spinner's stroke. It starts at 3 o'clock and runs clockwise on a y-down canvas.
- `LevelTrace`: a history of levels (0 to 1, oldest first) as a line with a fill under it, over
  guide lines at 1 and 0.5 (dashed) and a floor. Sample i sits `span - 1` gaps wide from the
  right edge back. `pointerX` (-1 for none) picks `pointedIndex` and `pointedAt` on their own
  signal, without a repaint; `pointedAt` keeps the last sample while the mark fades out.
- `Theme`: the colour roles from core's `theme` topic (colors.css as mars-theme renders it), and
  the colour functions: `alpha()`, `shade()` (gtk_hsla_shade: HLS, lightness and
  saturation scaled and clamped), `mix()`. An unknown role is white. Before core's first snapshot the process reads colors.css itself, so a
  window that opens before core answers (Settings is its own process) starts in the current
  scheme instead of blending over from the shipped palette, which stands in only when the file
  is missing. `#rrggbbaa` is CSS order; QColor's own parser would
  read it as `#aarrggbb`, hence the hand parser. A `SavedLookEngine` gets a `Theme` of its own
  that reads `theme.saved` (the saved look while a choice is tried); every other engine shares
  the one instance.
- `SavedLook`: a scene drawn in the saved look beside the live one (Settings > Theme's compare).
  It builds `scene` from module Mars in a `SavedLookEngine` of its own while `active`, with
  `properties` as its initial properties, and passes on only the ones that change. ADR 0009 has
  why a second engine. That engine loads Mars's QML under URLs of its own (`?saved-look`, through a
  URL interceptor). Qt keeps QML types per URL for the whole process, and compiled QML checks a
  typed argument (`slot: RecolouredPicture`) or an `as` cast against the copy loaded last. With
  shared URLs that was the saved engine's, so the live side's own items turned into null and its
  wallpaper stayed the old one. Only compiled QML does this: a slot's build (cachegen off) doesn't
  show it.
- `IconTheme` / `image://icon/NAME`: icons found as GTK finds them (Gtk.IconTheme): the theme
  named by `gtk-icon-theme-name` in gtk-4.0/settings.ini, Adwaita when unset, then hicolor.
  NAME is an icon name or an absolute path. `first()` walks core's `icons: [...]` for the first one the theme has. Symbolic icons come as their shape; Icon.qml tints them.
- `image://blurhash/HASH`: a BlurHash decoded at 32 px on its long side, in the requested
  size's aspect (the item's own, through `sourceSize`); the item stretches it. HASH is
  percent-encoded: the base-83 digits include `#`, `?` and `%`.
- `Clock`: `format()` writes with the C locale, because LC_TIME would give German month names and no
  AM/PM inside an English shell. `minute` changes 30 ms after each minute turns; QML passes it to `format()` only as a binding dependency. The timer is a
  CLOCK_REALTIME timerfd with TFD_TIMER_CANCEL_ON_SET: it fires on time after a suspend and
  after the clock is set, so no resume signal is needed. A new time zone doesn't wake it (the
  kernel's clock stays the same), so Format calls `readAgain()` when core's `region` names another
  zone. `minuteChanged` fires each time, because a new zone keeps the minute but not the text. `day` (local days since the epoch) changes only when the date
  turns; date words that say Today/Yesterday read it, so they stay right across midnight.
- `Coast`: kinetic scrolling for a touchpad; the numbers and why are in
  qml/design/CONTEXT.md, "Elastic and gestures". It ticks on the window's frame clock.
- `TipWindow`: Tip's popup window. QtWayland reads a popup's placement from the window's
  `_q_waylandPopupAnchorRect`, `_q_waylandPopupAnchor`, `_q_waylandPopupGravity`,
  `_q_waylandPopupOffset` and `_q_waylandPopupConstraintAdjustment` properties when the popup is
  created (each show), and LayerShellQt hangs it on a layer surface with get_popup.
  Its platform window exists only while `shown` (hidden means `destroy()`, not `hide()`).
  QtWayland 6.12 keeps a hidden window's wl_surface and EGL window, and a size set while hidden
  (the next tip's words) reaches the EGL window only at the first frame after the next show:
  Mesa still hands that frame a buffer of the old size, and a tip draws one frame, so a longer
  tip showed stretched and clipped and a shorter one shrunk, until something redrew it. A fresh
  window starts at the right size; its first frames still step through the screen's whole
  scale before the fractional one arrives, each drawn whole.
- `InkStroke` (inkstroke.cpp, softstrip.cpp): the lens's drawn loop: two
  wide blurred strokes (12 px accent at 0.75, the last quarter 30 px bright at 0.6, blur 10, sigma 5)
  under a tapered one (5 + 11 t^1.6 px, accent to bright on t²). Here each is one triangle strip
  with vertex colours: the blur is lanes across the stroke (0, 0.5 at the edge, erf of the half
  width over sigma in the middle), round caps are fans with the same lanes, joins are mitred
  (a turn sharper than ~75° falls back to the segment's own normal).
  Below two points it has no node at all, not an empty one: Qt's batch renderer leaves a node
  with no vertices out of every batch, and a later `DirtyGeometry` never puts it back (unlike
  `DirtyMaterial`, it doesn't ask for a rebuild). Until 6.12.1 some other full rebuild hid
  this, because any opacity change forced one. Since 6.12.1 the loop stayed undrawn through
  the whole drag and only appeared when release took its opacity below 1. A new node is
  always batched.

- `TerminalPicture` (terminalpicture.cpp): a recorded terminal screen (Settings > Terminal;
  qml/settings/CONTEXT.md, "Terminal"). Scene-graph text nodes with native rendering, as `Txt`
  draws: a painted item drew into a texture that the 1.6 fractional scale resampled, so the
  previews looked like soft pictures beside real text. Cells are laid out in the coding font at
  `pixelSize`, without hinting, so every run keeps its cell. No background: the page puts it on
  a `CardFace`. A line as wide as the recorded terminal (`columns`, less one) has a right-hand part:
  what follows its widest blank gap moves to the item's right edge (by how many more cells fit
  than were recorded; on a narrower item the gap shrinks to one cell), as zsh's RPROMPT sits at
  the edge of any window. Its nodes are rebuilt on `Theme.changed` and on new lines or fonts, never at rest.

- `RowLines`: a topic's `RowModel` cut into lines of `across` rows (`lineRows`, `firstRow`), for a
  ListView whose delegate is a line of side-by-side rows of their own heights, which a GridView's
  fixed cells can't give. A row update changes only its line's data; inserts and removes change
  the lines from there on and add or drop lines at the end, so the view never resets for them
  (a reset rebuilds every delegate). Only `across` or a source reset resets it.

- `WholeTextEdit`: the TextEdit under `ReadText`, which draws rich text whole. Qt's TextEdit
  draws only the blocks inside its Flickable once its text passes 10,000 characters, and
  scrolling back up can't step over a table (a nested frame): the search for the first block in
  view stops at the table, starts below it, and draws nothing until the table is on screen
  again (Qt 6.12, still in Qt's dev branch). So rich text clears `ItemObservesViewport` at the
  polish after each text or format change, which runs after `setText` raises the flag. Plain
  text has no tables and keeps the culling. A 256 KB README drawn whole costs about 55 MB more
  than culled, only while it is shown.

## FingerprintPrint

The fingerprint drawing of Settings > Fingerprint, the lock and the administrator prompt
(qml/design/parts/fingerprint). Its ridges are rings of an oval cut into pieces by uneven gaps (a
fixed-seed generator, so every run draws the same print) and clipped to the finger's outline, in a
100 x 128 unit box fitted into the item. Each piece has an order, its distance from the centre
bent into uneven lobes, so `lit` (0 to 1) lights pieces from the centre outward in patches: piece
i's accent alpha is `lit * count - i`, clamped. Twelve rings give the full drawing's 45 pieces
(the adding view and the invite); a smaller item gets fewer rings (one per 2.6 px at least, never under three) with
wider gaps and a line of at least 1.3 px. Below a fifth of the unit box (the 18 px row mark) the
print has its own small look: rings from the third place out, one per 2.4 px, the inner ones
whole and the rest cut once, and a 1.2 px line rounded to whole device pixels, so it reads as
a print instead of a few broken arcs. Pieces are made once per ring count and look and shared by every item (made on the GUI
thread, only read in `paint`), never per frame; a paint happens
only when `lit`, `ink`, `accent` or the size change. A transparent `ink` draws only the lit
pieces, so a lit layer can fade over a dim one by opacity.

## CoffeeCup

The Stay Awake cup. It is drawn on the icon font's
24-unit grid with the font's own outlined-cup shape, so it has the weight and size of the glyphs
beside it (a thin stroked cup looked out of place in the bar); the coffee fills the inside to the
battery level, with no charging mark (a bolt beside the cup is noise). `size` is the pixels of the 24-unit square: the bar's glyphs at 12 px fill about
13. `steaming` adds two wavy wisps and the room they take above the cup. The
steam steps through four poses, a bend climbing a quarter wave each 333 ms, and nothing runs
between steps. The steps run only while `steaming` and `OnScreen.decorates`: a still cup in the bar (no wake-ups while the screen rests), steam only in the
Power panel.

## Theme changes blend

A new palette from core's `theme` topic is not swapped in: `Theme` mixes every role from the old
colours to the new on one GLIDE spring, stepped by one 8 ms timer that emits `changed()`, so
every window of the process (the shell's panels too) blends at once with no animation of its own.

## PixelSnap

An item drawn through `layer.enabled` is a texture sampled nearest, 1:1 with device pixels.
When its left or top edge lands exactly half a device pixel off the grid (scale 1.6 makes that
common: the bar's title sat at device x 346.5), every pixel centre falls on a texel border and
rounding picks texels unevenly: doubled and dropped columns. Plain text never shows it, since
glyphs snap. `PixelSnap.active` on the layered item moves it by the leftover fraction through
a transform (layout untouched), checked each drawn frame and after each swap, so it follows
moves of its parents and costs nothing while nothing draws. `layer.smooth` was the other
answer and blurred the text. An item with its own `transform` list or a scale doesn't use it.

## Liquid

An item that draws nothing: it is a texture provider, set as a ShaderEffect's sampler, holding
`liquidmath`'s carried distances in px (x, y in the first two channels of a 53 x 28 RGBA16F texture;
QRhi has no two-channel half float). It is on the window's frame clock from the first move or press
until everything is within a quarter pixel of its place, then clears to exactly zero and stops. The
provider and its texture belong to the render thread, which is why they are let go through a render
job.

## OnScreen

`visible` and `Window.visible` stay true for a window on a Hyprland workspace that isn't shown,
so a loop gated on them kept running there: a GIF in the explorer's preview cost ~1% CPU and
~17 wake-ups a second with nothing drawn. QtWayland 6.12 calls such a window not exposed:
Hyprland adds the xdg_toplevel `suspended` state to its configure when the workspace is hidden
(and drops it when shown), and a frame callback that doesn't arrive within 100 ms also counts.
Each change reaches the QWindow as a `QEvent::Expose` (QWindow has no signal for it), which
`OnScreen` watches through an event filter. `OnScreen.shown` is the item's `visible` and its
window's `isVisible() && isExposed()`; a window that shows without focus stays shown. Losing
only the expose keeps `shown` for 2 s first: a late frame callback (a busy machine, a VM while
fwupd starts) flipped it for a moment, and a page whose topics follow it (Drivers, Activity,
Extensions, Game) let go of its data and sat blank while core read it all again. A hidden
workspace stays unexposed, so it still drops after the hold (its loops tick 2 s more, unseen);
an item or window hidden drops at once. Loops
(spinners, progress, animated pictures) run on it, and those that only decorate (steam, shimmer, the
lens wash, the moving backdrops, the shortcut demo) on `OnScreen.decorates`: shown, and Reduce motion
off.
One-shot motion that picks animate-or-jump keeps the plain `visible` check: a window isn't
exposed until its first configure, and a late frame callback would make it jump.

## KeyDriven

`KeyDriven { window }` is `on` once a key that moves or presses things is used (Tab; arrows, Enter and
Space outside a text field) until the next pointer press, wheel or touch. Typing changes nothing.
Scrolling to what has focus and moving focus for somebody hang on it (`SettingsPage.byKeys`), so
somebody using the mouse never sees either. It filters the window's events, so each Settings page
gives it a window only while the page is visible.

It hands the window a Tab press itself and tells `tabbed(from, step)` when that is done, before anything is
drawn. Moving focus on from a handler of the focus change instead goes wrong: Qt is still giving focus to
the scopes around the item then, and takes it back from an item outside them.

## TabFence

`TabFence.active` on an item keeps Tab going round inside it and lets Tab from outside pass it by. It is
Qt's own flag (`QQuickItemPrivate::isTabFence`, what a modal `Popup` uses), which QML can't reach.

## RoundedBox

A `Rectangle` with radius draws circular corners; `RoundedBox` draws the superellipse every card
shader draws (`shaders/roundedbox.glsl`), with Rectangle's property names so a migration is a
rename. Differences from Rectangle: a border shows only once its colour has alpha (colour
defaults to transparent, width to 1; Rectangle draws black when only the width is set), its
width is not rounded to whole pixels, and `gradient` takes a `Gradient` object, not a preset.

It batches. All of a box's shape rides in vertex attributes and the material's `compare()` is 0
for any two boxes, so Qt's batch renderer merges neighbouring boxes into one draw call. Qt merges
two nodes only when they share the clip, the inherited opacity (`qt_Opacity` is one per batch),
the drawing mode, the material type with `compare()` 0, and the same `QSGGeometry::AttributeSet`
pointer, which is why the attribute set is one static object. The vertex coordinate is attribute
0 (two floats, `PositionAttribute`): in a merged batch the renderer moves it into the batch
root's coordinates on the CPU, so the fragment shader never derives the shape from the position,
only from the box-local attribute beside it. The vertex shader needs its batchable variant
(shaders/CONTEXT.md). Different opacities, clips or a layer between boxes split batches; nothing
in the item does.

The quad reaches 1 px past the bounds so the antialiased edge isn't cut. A gradient cuts it into
bands at the stops inside it (vertex colours, premultiplied, as Rectangle's own node does); a
lone stop or no gradient is one band. Geometry is rebuilt only on `update()`, which only a
property, a gradient stop or a size change calls.

With `Concentric.minimum` set on the box it draws the attached corners and ignores `radius` and
the per-corner radii (its own `radius` property keeps its value; readers want
`Concentric.largest`). The attached object is created whenever QML first touches it, which can
be after `componentComplete`, so `Concentric` hands itself to the box when it is created.

## Concentric

The attached type that nests corners. `Concentric.radius` (>= 0) declares a container: its
bounds with that corner. `Concentric.minimum` (>= 0) turns an item into a nested one: per
corner, R minus its distance (max(dx, dy), clamped at 0) from the container's same corner, in the
container's coordinates, never below the minimum. An item outside any container gets the
minimum. On an object that isn't an item but has a `contentItem` (an `AppSurface`, a window),
the attached object is its content item's.

Containers are found lazily. QML enables bindings at the end of a creation in reverse order, a
child's before its parent's, so a nested item's minimum usually arrives before its container's
radius. Each nested item is on one process-wide list; when an item starts being a container
(its radius goes from unset to set) the nested items below it look for their container again.
That walk over the list happens only when a container is declared, at creation.

A nested item listens only to what moves it against its container: x and y of itself and every
item between, its own and the container's width and height, the container's radius, and the
parent of itself and every item between (a new parent means a new search). Distances add up x
and y, so a scale or other transform on the way doesn't change the corners. Nothing runs at rest.
`cornersChanged` (all five corner properties) fires only when one of them changed.

A container's bounds are its item's, unless it is given others (`setBounds`, in its item's
coordinates): `BarLayout` makes each bar piece a container with its island's box, since a piece
is not a child of the pill drawn under it and moves on its own. The radius goes back to unset
when the islands are not drawn.

An item with no parent keeps its corners and does nothing until it gets one. An item being
destroyed loses its parent inside `~QQuickItem`, after its subclass's destructor ran: a recompute
there would call into a half-destroyed `RoundedBox`.

## BarFaces

The bar's faces in every shape, one list model (`BarLayout.faces`), in the band's coordinates.
`BarLayout` owns it and hands it the island boxes at the end of each polish, so a shape that
turns islands on is placed against the boxes that shape lays out, never the ones before it.

- A face is a rounded box (`left`..`right`, `top`, `height`, `corner`, `edge`: the hairline and
  rim's share) and the span of it that shows (`shownX`, `shownWidth`). `GlassFace` draws its box
  from `boxX`, `boxWidth` and the item is the span, so a face can be cut straight.
- One face to several: each island starts as its tile of the old face, cut at the midpoints
  between neighbouring islands. A tile's box reaches the face's height past each cut, which
  keeps its curve, rim and hairline off the cut and gives every pixel inside it the depth it
  has in the whole face: the tiles together draw the old face exactly, so the swap is not seen.
  Several to one is the same in reverse, with the cuts taken once from where the islands are
  when it starts; when everything settles the tiles become the one face. A tile's straight
  side rounds off as its box closes on its span.
- One `Animated` steps every value of every face, the band's `top` and the `ground`, and sends
  one `dataChanged` a frame: a `Spring` per value would send one per value. Positions settle
  within half a pixel, as an arrival does, so the merge and the shrinking room wait for no tail.
- `roomAbove` (the room over the band) grows the moment a shape needs more and shrinks only
  when the glide has settled, so a face is never cut by the bar's surface.
- A shape not known yet (`shape` empty, drawn as Full) and the first one known are placed at
  once, the ground too. After that a shape change glides on GLIDE and `solid` fades the ground
  on FADE; a new `glass` (the material's opacity being dragged) takes effect at once, as the
  panels' does. A move of the islands at rest (an item opening) is taken at once; during a
  glide it becomes the glide's new target.
- With Reduce motion on a shape is in place on the next frame, and the ground still fades.

## App icons

`IconTheme` is the one place that turns an icon's name into a file, on the GUI thread (QIcon isn't
safe off it), for `image://icon` and `AppIcon` alike. `IconFiles` looks through the theme's folders
itself, by exact name: a `Scalable` drawing first, then the folder of 256 px or the smallest above
it, else the largest. It keeps what it found and what it didn't until a theme's folder or an
applications folder changes: a package that brings icons rewrites `icon-theme.cache` in the theme's
folder, and an app put in a home folder brings a desktop entry. `IconTheme.revision` then moves,
and QML passes it along only as a binding dependency. core's `launch/icon_file.rs` stays: it answers in another process,
for a plugin that wants about 128 px.

An app's picture is `image://appicon/LOOK/SMALL/SIDE/MODIFIED/FILE` (FILE in base64), drawn on the
provider's own two threads: Qt has one image thread for everything. `AppIconShelf` keeps the latest
4 MB of finished ones, and one it holds is named `image://keptappicon/...` instead, which Qt draws
at once: a list whose delegates are rebuilt on each key press doesn't blink. A picture that couldn't be
drawn is kept too, as none.

- The verdict and the color behind the icon are worked out once per file and modification time,
  on a 256 px drawing, and every size uses them. A picture up to `Tokens.appIconSmall` logical px fills at
  least 0.8 of the tile, so a row's icon isn't a dot.
- `original` is the finished picture. `own`, `logo`, `tinted` and `tile` (no file) hold amounts, not
  colors, for `appicon.frag`: red the light ink, green the dark ink, blue the sun's, alpha the
  squircle; what the inks leave is the tile's.
- `logo` is a one-color icon in the light ink, only in Tinted: FILE is a name in the downloaded
  set (`TintedIcons`, core's `tinted_icons`) or the path of the app's own `-symbolic` icon. The
  set goes by icon name first, then by the name of the file the theme gave. An app with neither
  is `tinted`.
- `own` swaps the two colors Mars's icons are drawn in for pure red and blue before decoding, so a
  new one must use exactly those (mars/.local/share/mars/brand/README.md); a file without both is
  drawn as any app's.
- A frame is a band along the edge on three sides or more, then a clear step to another even
  color, 5 or 10 of 100 in: a framed square zoomed to fill would lose its rim to the squircle.

- `DragPointer`: Qt delivers a drag only when the pointer moves, so items that change under a still
  drag get neither the highlight nor the drop. It repeats the last position with each drawn frame
  while a drag is over the window; `ended` comes after a leave or drop was delivered.
- `BeforeFrame`: `ask()` runs `due` once in the polish of the frame about to be drawn, after every
  binding has followed. `Timer { interval: 0 }` waits for the next animation tick, a frame late,
  and `Qt.callLater` may still run after its component is gone.
