# shaders

Fragment shaders for `ShaderEffect`s in `qml/design`. QML sets each uniform by name, so the
uniform blocks are the interface: renaming or reordering a member breaks the QML side.

A uniform is never named after a GLSL built-in function (`step`, `mix`, `length`, ...).
SPIRV-Cross renames such a member (`_step`) in the GLSL it writes for the OpenGL backend, while
the reflection keeps the first name, so the backend finds no such uniform and it stays 0 with no
error.
`qsb --dump` shows the GLSL as the backend gets it.

Shared functions live in `.glsl` files that shaders `#include` (each including shader declares
`#extension GL_GOOGLE_include_directive : require`): `roundedbox.glsl` is the one rounded-rect
distance and its pixel coverage, `erf.glsl` the Gaussian edge every soft shadow uses. They are not
listed in `qt_add_shaders`: qsb would compile them as shaders. qsb writes a depfile, so Ninja
rebuilds every shader that includes an edited file.

Corners are superellipses, |x|^n + |y|^n = r^n, the curve Hyprland draws for `rounding_power` n,
so a window and a shell card with the same radius have the same corner. The radius is where the
curve ends, so an n = 4 corner reads smaller than a circle of the same radius. n is
`CORNER_POWER`: the repo's `theme/corners.toml` `power`, which mars-theme also gives Hyprland;
CMakeLists.txt reads it (`corner_shape`) for the shaders (qsb `DEFINES`) and for C++. The radii
are not built in: `Tokens` takes them from core's `corners` topic, so a change shows at once. As the radius nears half the shorter side, from `CORNER_CIRCLE_FROM` of it, n eases to 2,
so capsules and circles stay round and a pill morphing into a card has no jump; windows never get
near it. A radius past half the shorter side is cut to it (as the blur region's rows are), or the
two corners overlap into a pointed lens. A superellipse has no closed-form distance: `roundedBox` divides by the curve's slope,
which is exact at the edge on the diagonal and the axes, so edges, hairlines and shadows keep their
width; deeper inside it eases back to the plain distance, and only far shadow tails see the gap.

`picture.vert`/`.frag` and `roundedbox.vert`/`.frag` belong to C++ materials
(`PictureMaterial`, `RoundedBoxMaterial`), not to ShaderEffects. A material whose nodes Qt's
batch renderer merges draws with the vertex shader's batchable variant, which qsb adds only with
`BATCHABLE` (it is on for every `.vert`). That variant takes vertex input location 7 for the
batch's z order, so a material's vertex shader uses locations 0-6 only.

## What each shader draws

- `blur.frag`: one direction of a Gaussian, to 3 sigma each side, `texelStep` apart (one texel
  across or down); `BlurredCopy` runs it twice.
- `shadow.frag`: a box shadow on a card. Each layer is a Gaussian-blurred rounded rect,
  sigma = blur / 2, computed as erf of the signed distance (Abramowitz-Stegun 7.1.26,
  |error| < 1.5e-7). The shadow is cut out under the card: the glass is translucent and must not
  darken itself. `layer1`/`layer2` are (y offset px, blur px, alpha); `cardOrigin` is where the
  card sits inside the item, in px.
- `glow.frag`: the same erf blur, three coloured layers over each other.
- `round.frag`: clips to a rounded box, with a one-pixel soft edge.
- `roundmask.frag`: the same clip to a box that moves inside the item: `boxCentre`, `boxHalf` and
  `boxCorner` in px of the item. `ProgressButton` narrows its pill into a ring through it; the
  box is the animated thing, the item's size never changes.
- `expand.frag`: `Expand`'s page growing out of its source. The page layer is drawn moved by
  `pageShift` (rounded to whole px, so text stays sharp), the source's grab (`ghost`) over it
  from the box's top left at `ghostSize` and `ghostOpacity`, and both cut to the box by
  `roundedBox`, the corner the sources are drawn with (`RoundedBox`, card shaders), so the
  landing matches them (`qml/design/MOTION.md`, Expand).
- `tint.frag`: a symbolic icon in one colour. A QColor
  reaches a ShaderEffect premultiplied, so `tint` is used as is.
- `dent.frag`: a demo window pressed in under a click, as mars-press bends a real one: inside
  `radius` each pixel reads from `1 + amount * (1 - r²)²` times as far from `centre`, outside it
  the face is copied untouched.
- `grey.frag`: greyscale (Rec. 709 luminance, alpha kept): a picker tab that
  isn't chosen.
- `pill.frag`: the workspaces' pill. The labels (the source) are drawn white, alpha only; inside
  the pill they take `ink`, the pill itself `fill` (both premultiplied). The labels outside are
  drawn separately in fg, so a label turns colour exactly at the pill's edge, rounded ends
  included. `pill` is (x0, y0, x1, y1)
  in the item's px.
- `marquee.frag`: the line's ends fade over `fade` px through an alpha mask, so what is
  behind shows through. The left end fades only once the text has moved (`fadeLeft`). It also
  slides the line, by `slid` px round a loop, so the line's own layer is drawn once.
- `fadeedges.frag`: the same mask along y, both ends The top
  `hold` px are hidden before the top fade starts: what a page pins there covers them.
- `seekbar.frag`: a capsule line, the played part over the
  track, and a knob with an outset shadow (`knobShadow` is y offset, blur, alpha, as
  `shadow.frag`'s layers). A knob under half a pixel isn't drawn.
- `hills.frag`: a Gaussian hill per band over the played part, drifting
  with `time`, tapered by sin^1.2 toward both ends of it, each band in one of three shades over
  the ones before.
- `wipe.frag`: one sung word: the text texture is drawn in fg at full
  alpha, and the shader gives it `litAlpha` up to `front` and `unlitAlpha` past it, across a
  linear `edge`; a held word adds a ring-sampled blur of the lit part under it (the glow).
- `coverwash.frag`: blurred (a full Gaussian to 3 sigma, 25x25 taps on
  mip level 1, sigma `sigma` in uv; a short square kernel on a coarser mip
  left square blotches that the turning copies showed),
  saturation x `saturation` (mixing with Rec. 601 grey), and the
  cover's mean Rec. 709 luminance (the 1x1 mip) capped at `meanCap` on a dark theme, kept above
  1 - `meanCap` on a light one. `soft` adds a radial mask (0 at the
  centre, 181 mid-edge, 255 in a corner), solid to 60, gone by 181, to the power 1.5.
- `spotlight.frag`: the box selection: black outside a rounded hole (even-odd), and
  the aura: a 30 px stroke 4 px outside the hole, blurred 26 (sigma 13, erf of both edges),
  coloured by a conic gradient (0 at the top, clockwise, `spin` degrees on) through red,
  orange, yellow, green, teal, accent_dim, purple and red at 0, .12, .25, .42, .58, .75, .9, 1.
- `cornermarks.frag`: the brackets: corners of radius min(16, half a side), arms
  max(r, min(34, side / 2.5)), a 4.5 px line with round ends.
- `aurora.frag`: a device's face (`DeviceOutline`): `base` lighter at the top, a darker pool of
  it low left, `second` low right, `third` (lightened) top left; each pool fades linearly to
  nothing at 70-75% of its ellipse, in the body's own fractions, so the look stretches with the
  device's aspect. Clipped to the body by `roundedBox`, each quarter with its own `corners`
  radius (x top left, then clockwise).
- `wash.frag`: six radial gradients (stops 1, 0.45 at half, 0 at the
  edge) over each other, centres drifting 0.025 of the screen with sin/cos of `time`.
- `recolour.frag`: the wallpaper recolour, the same formula as core's `mars-recolour` (one
  Gaussian weight per palette colour, sigma 42/255 on Rec. 601-weighted distance, the nearest
  colour pulled 0.6 more, 0.55 of the luma kept, mixed at `strength`). The palette is a 17x1
  texture (`paletteStrip`, from `image://palette/...`, src/design/paletteimage.cpp) read at texel centres: legacy GLSL
  ES has no texelFetch. The texel is unpremultiplied before mapping. Pixels left of `from` (uv x)
  are left alone, which is the before/after compare. `radius` rounds the corners in the same pass.
  `blurShare` mixes in `blurredSource` (a blurred copy of the same picture, read at the same
  coordinate; skipped at 0) before the recolour, and `brightness` scales the result (1 leaves it).
  The wallpaper's parallax is in the same pass, a shift of where each pixel samples from: with
  `parallaxShift` and `parallaxPush` 0 it samples exactly where it always did, so the lock faces
  and every other picture stay the identity. Otherwise it zooms about the centre by 1 + 2.2 x the
  larger axis of the sideways shift and adds `parallaxPush` x (the pixel's distance from the
  centre), so near things also spread outward (a step back), then walks planes from near (1) to far (0) along the shift and takes the first plane
  the depth map (`depthMap`) reaches, interpolated between the last two: far is the still plane,
  near things move the full shift, and the far plane always reaches the map, so the walk ends
  there. One plane per 1.5 map pixels of shift (`depthMapSize` is the map's size: legacy GLSL
  has no textureSize), at most 32, the loop bound a constant with a break for GLSL ES 1.0. The
  shift is in picture widths on both axes (y is scaled by the aspect). Depth reads use
  `textureLod` at level 0: they sit in a loop that breaks early. The picture is read with
  `textureGrad` and the unshifted coordinate's derivatives: a mipmapped picture (the overview's
  cards) would otherwise pick a blurry mip along every depth edge, where the shifted coordinate
  jumps between neighbouring pixels.
- `planet.frag`: the Welcome's globe. Each pixel inside the dome is a point on a unit sphere,
  turned into the planet's frame (a fixed roll and tilt, then `turn + spin` about its axis),
  read from the equirectangular colour map and the relief normal map. The seam: of the
  longitude and the same longitude shifted half a turn, the one with the smaller `fwidth` is
  read (with `fract`) through `textureGrad`, so the mip level never jumps at the wrap. The
  colour map is graded (saturation, contrast, gamma, a dust tint), lit by `sun` with a soft
  terminator, a little light on the night side, a warm rim toward the sun, and outside the
  dome a two-falloff halo on the lit side. The card's rounded corner cuts it (`radius`).
- `flow.frag`: the Settings hero tile: two sine fields mixing bg, accent and green, and a white
  glow orbiting once per `time` cycle of 6 s; every term is periodic in it, so time can run on.
  `carried` is a `Liquid`: how far, in px, the liquid has moved what is drawn at each point. All
  zero, it is the plain animation.
- `glassdigits.frag`: the lock clock's glass (`GlassClock`): `mask` is the digits' stencil,
  `wall` the backdrop's blurred texture and `wallRect` where the clock sits on it. `melt`
  thresholds the stencil's alpha (0.36-0.52) while two digits blur into each other; `solid`
  blends to one flat colour for the start of the flight out of the bar.
- `melt.frag`: two icons blurred together, cut back to one hard shape: `cut` is the alpha kept, lower
  while they mix because two half-faded thin shapes never add up to half, `steep` how hard the edge.
- `slashed.frag`: a slash drawn over an icon from `from` to `tip`, with the gap the icon font leaves
  on its upper side. Lengths are the font's 24 units to the em, `extent` the item in them.
- `vignette.frag`: a radial gradient (120% x 95% at 50% 46%, transparent at 48%, black at 42%) over
  a top and bottom linear shade, the lock's vignette.
- `roundedbox.vert` / `roundedbox.frag`: `RoundedBox` (src/design/CONTEXT.md). No uniforms but
  `qt_Matrix` and `qt_Opacity`: everything about the box is a vertex attribute (its position
  from the centre, half size, the four radii in top-left, top-right, bottom-right, bottom-left
  order, fill, border colour and width), because a merged batch draws many boxes with one
  uniform block. The fill comes per vertex, so a gradient's bands interpolate between stops.
  The corner's radius is picked by the quadrant the pixel is in. The border lies inside the
  bounds as a Rectangle's does: fill cover `edgeCover(d)`, inner cover `edgeCover(d + width)`,
  out = fill * inner + border * (cover - inner), premultiplied.
- `appicon.frag`: an app's icon from the amounts of three inks over a tile that runs from
  `tileTop` to `tileBottom` (src/design/CONTEXT.md, "App icons").
- `dockflash.frag`: the light passing over a dock icon (`DockFlash`), in one quad over the icon and
  `reach` px around it. Inside the icon: a warm band laid over the picture, so it shows
  on a white icon too, with an added near-white core that shows on a dark one. Outside it: a halo
  that is gone at `reach`; the slot stands over its neighbours meanwhile, so it falls on both alike. `passed` runs 0 to 1 and drives both;
  `sheen` 0 leaves the halo alone. The icon's edge is worked out, not read from its
  picture, so an icon that is missing or still loading flashes too; `CORNER_POWER` is used as it is,
  not eased to a circle as in `roundedBox`, because `squircleCover` (src/design/appiconjudge.cpp)
  cuts the pictures that way, with `radius` its 0.45 of the side.
- `daylight.frag`: Settings' world map: a round dot for each lit pixel of `land` (one pixel a dot,
  1-bit, its rows spanning `landLatitudes`, the map `latitudes`, both north then south in degrees;
  longitudes -180 to 180), from `nightColor` to `dayColor` by the sun's height at the dot.
  `sunAt` is where the sun stands overhead (longitude, latitude, in radians). Light begins a
  little below the horizon and is full about 10° above it, so the edge of day reads as dusk.
