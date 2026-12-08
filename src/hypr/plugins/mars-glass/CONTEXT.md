# mars-glass: context for agents

What the code can't show: which Hyprland 0.57 internals it hooks, why there, and what was
found in Hyprland's source (`src/render/OpenGL.cpp`, `ElementRenderer.cpp`, `gl/blur/Kawase.cpp`).

## Where Hyprland draws a blurred backdrop

Every blurred backdrop ends in one call, `CHyprOpenGLImpl::renderTextureInternal(blurredBG, box, data)`,
with the box in monitor px, `data.round`/`roundingPower`, the damage and clip, and
`primarySurfaceUV*` giving the box's place in the blurred texture. It is reached two ways:

- **Surfaces** (windows, layers, popups): `renderTexture` with `blur` → `renderTextureWithBlurInternal`,
  which draws `data.blurredBG` first (after a stencil pass of the window itself when it has to
  discard), then the window.
- **Rects** (fadeouts, mars-hyprskeleton's cards): `renderRect` with `blur` →
  `renderRectWithBlurInternal` → `renderTexture(blurredBG)` with `allowDim = false`.

`blurredBG` is either the monitor's precomputed blur (`new_optimizations`, `xray` or tiled) or
a live blur made for that element by `IHyprRenderer::blurMainFramebuffer` (floating without
xray). Both are already through Kawase and its finish shader.

## The hooks

| Hook | Why |
|---|---|
| `renderTextureWithBlurInternal`, `renderRectWithBlurInternal` | arm `g_pending` for the duration: the texture to swap (`data.blurredBG`) and its surface's cards, or for a rect the first draw with `allowDim` off |
| `renderTextureInternal` | the armed backdrop draw goes through `drawLens`, which repeats that function's set-up (renderModif, projection, custom UVs, clip and damage scissors, dim tint) with the lens shader; so does the backdrop of an armed matte draw (below), before the window itself; every other draw goes on untouched |
| `IElementRenderer::drawTransformedWindow` | arms `g_matte` for the duration when the window's transformers keep its geometry (below) |
| `IHyprRenderer::blurMainFramebuffer` | Kawase's finish pass writes only the damage it is given and the work buffer is cleared, so a live backdrop is blurred `reachPx` further out for the bend to read |
| `CHyprGLRenderer::expandBlurDamage` | blur damage grows by the same reach; its `(…, 2)` call in `CRenderPass::render` also hands over the live-blurred elements' boxes |
| `IHyprRenderer::preBlurForCurrentMonitor` | brackets the monitor's pre-blur, which itself runs through `blurMainFramebuffer`: the unblurred copy taken inside goes with the monitor's blur framebuffer (below) |
| `CRenderPass::render` | the pass redraws live glass only where damage meets its box (`Pass.cpp`, `blurRegion.intersect(m_damage)`), but the lens reads up to the reach outside it: damage within reach of last frame's glass boxes adds the glass within reach of it. Cheaper than growing all damage by the reach, and last frame's boxes suffice because glass that moved or appeared is damaged whole. Nested passes (window transforms) are canvas space and pass straight through. So do off-screen renders: every `endRender` runs the pass at depth 0, snapshots and screencopy too, so only `ctx.m_mode == RENDER_MODE_NORMAL` reads and replaces the monitor's boxes. A depth-0 pass's end gives the live unblurred copy back |

Why not a blur provider or the finish shader: providers are a closed `eBlurType` switch
(`gl/blur/Factory.cpp`, `decoration:blur:variant`), and with the precomputed blur the finish pass
runs once per monitor with no surface's shape. The backdrop draw is the one place that knows
each surface's box and corners, and it is already one quad per surface: the lens costs no extra
pass, only up to six texture reads instead of one inside the edge band.

## The lens profile

The band (`width`, up to 44 px at scale 1, at most 0.24 of the shorter side) is a convex bevel
rising inward: a squircle of power 3, height = width, flat at the band's inner end, on a base
`BASE` (0.3) thick. A view ray straight down refracts at its surface (`refract`, IOR 1.5); its
sideways travel is that per unit of depth times the glass under the point (`BASE + z`), so a ray
near the rim, where the glass is thin, travels less. Power 3 keeps the offset's slope 0 at the inner
end (no crease in the magnification there). The squircle's side is vertical at the rim, which put
about 30% of the pull into the last 1.3 px and shimmered; the bevel is read at
`held = s - m * s^(1/m)` instead, `m` being 2.5 logical px of the band (at most 0.25), which stops
`m` short of the rim and gets there with slope 0: the outermost px hold the rim's shift. The shift
is normalised by its value there, so it rises monotonically from 0 to exactly 1 at the rim (checked
for every `m`), times `uBend * uEdge * width / 44` along the outward normal `n`. `reachPx`
(`bend * CHROMA_SPREAD * scale + 2`) still bounds every read. `BEND_PX_PER_UNIT` is 0.8: the
pull 3 px in, and the mean over the band, are within about 10% of the old vertical-rim profile at 1.5.

## The unblurred edge (`sharp.cpp`)

Bending the Kawase output only smears; the edge band reads an unblurred copy of the same backdrop
instead, mixed in by `smoothstep(0.3, 1.0, t)` (all sharp at the rim, all blurred from 0.3 of the
way out inward), with the same chromatic split. Taps: three into the blur and, where the mix is
above 0, three into the copy.

The copy gets the blur's tone (`blurTone`), so the two meet without a ring: Kawase's prepare
(`blurprepare.glsl`: `gain` by `decoration:blur:contrast`, times `max(1, brightness)`, stored
0..1), `blur1.glsl`'s vibrancy once per down pass (`passes`, `vibrancy`, `vibrancy_darkness`),
and the finish's `min(1, brightness)`. Noise is left out. These are not neutral while the lens
draws: window-choices.lua only zeroes its own darken squeeze then, and keeps Hyprland's
contrast 0.8916, brightness 0.8172 and vibrancy 0.1696. The values are read per draw from the
same `decoration:blur:*` values Kawase reads. Only the default variant (`decoration:blur:variant`
0) is matched; other variants finish otherwise, and a work buffer that needs colour management
(HDR) is converted to sRGB and back around these steps: neither keeps a copy, so the edge bends
the blurred backdrop alone there.

Where the copy comes from: both blurs go through `IHyprRenderer::blurMainFramebuffer`, which blurs
`ctx.m_backdropCaptures.back().framebuffer` if there is one, else `ctx.m_data.currentFB`
(`mainBlurSource` mirrors that choice), into a work buffer of the monitor's size (`getWorkBuffer`).
After the original returns, `keepSharp` blits (`glBlitFramebuffer`, nearest, scissor off as
Hyprland's draws leave it, bindings restored by a `CFramebufferBindingGuard`) the same region the
blur was given, already grown by the reach, from that source into one of the monitor's work buffers
of the source's size and format (`getUnusedWorkBuffer(format, description, size)`, which also
drops the buffer's mirror attachment: a blit writes every draw buffer). Kawase scissors every pass
to those damage rects as they are, and draws a monitor-box quad over identically sized buffers, so
a px is the same px in source, blur and copy: the lens samples the copy with the blur's UVs.

- **Live** (`copies.live`, per monitor): taken on a live blur only when the draw that asked for it
  bends (`bendsHere`: a blurred rect is armed by then; a surface is blurred in
  `IElementRenderer::drawTex` before its draw, so its set is read from the context, a window's
  surfaces and popups carrying `currentWindow`). Matched by the returned work buffer's texture
  (`WP`), which Hyprland draws right after. The buffer goes back to Hyprland's pool when the pass
  at depth 0 ends (`releaseLive`), so blurs of other sizes in one frame each get a pooled buffer
  of their own size, nothing is reallocated per frame, and idle buffers expire with Hyprland's
  (5 s). Cost: one blit per bending live-blurred element, of only what the lens reads unblurred
  (`sharpArea`): the ring between the blur's shape box grown by the reach and that box shrunk by
  the band from `SHARP_FROM` in plus the corner radius, so a window's interior is never copied.
  The lens only reads outward from a px (refraction never points in), which is why the inner edge
  holds. No shape (rotated, the pre-blur) or a surface with its own cards: the whole blurred area.
- **Pre-blur** (`copies.pre`, per monitor): `preBlurForCurrentMonitor` blurs the whole monitor
  (`CPreBlurElement` requires full damage) through `blurMainFramebuffer`, then draws the result
  into `resources()->m_blurFB`. Made only once a lens draw asked for the monitor's blur texture
  and found no copy (`sharpFor`): that sets `preWanted`, `m_blurFBDirty` and damages the monitor,
  so the next frame's pre-blur keeps one; that also covers the hooks going in and the bend being
  turned on. The hook marks the call, the blit inside goes to the pre copy, and after the original
  the copy is matched to `m_blurFB`'s texture (the same object across reallocs). The match is
  dropped at the start of every pre-blur, so a blur redone while no copy was taken is never paired
  with an old one. Asked once per monitor, so a buffer that can't be copied (HDR) never loops.
  A pre-blur whose last copy no draw used (`preUsed`) takes none and frees the buffer, so an
  animated wallpaper behind no bending glass costs nothing.
  Cost: one full-monitor blit per pre-blur, which Hyprland redoes only when `m_blurFBDirty`.

Fallbacks to the blurred backdrop alone (`uHasSharp = 0`, no visual break): an isolated scene's
pre-blur (its own `CSceneResources` blur framebuffer: no copy kept), a source whose size differs
from the blur's (a nested pass at `fbSize`), no pooled buffer of the source's format, Hyprland's
"null fb texture" error path, the variants and HDR above, the first frame of a pre-blur's glass.

Copies go with their monitor (`monitor.removed`, listened to while the hooks are in), with the
hooks, and when no set bends (`dropSharp`, EGL context made current; the work buffers'
destructors free them).
`CMonitor::resources()` is a `WP` over a `UP`: never `.lock()` it (that asserts), use `.get()`/`->`.

## Two option sets, and no hooks while both are off

`bend rim darken` are for windows, `panel_bend panel_rim panel_darken` for layer surfaces (the
shell's bar and panels): a texture draw whose `data.currentLS` is set, or whose surface's view is a
layer surface, takes the panel set. Blurred rects take the windows set, but only those that are a
window's glass (`isWindowGlass`). The blurred rects of 0.57.2 (`Renderer.cpp`, `renderRect` via
`GLElementRenderer`): the fill under a window smaller than its box (sets `blurOwner`), a closing
window's backdrop (the fadeout pre-blur, rounded as the window; only `CWindowFadeout` adds one),
the special workspace's backdrop (whole monitor, unrounded, no owner), group bars with
`group:groupbar:blur`, and mars-hyprskeleton's cards. Armed: an owner, or a rounding above 0;
never a rect over the whole monitor. Rounded group bars pass that test (opt-in, left as is); a
closing window with no rounding goes plain. Damage reach (`reachPx(scale)`) is the larger of the two sets', since the pass and
blur hooks don't know which element they serve.

The bend and rim are drawn under what the surface puts on top. A window's own content covers them
at its opacity (Clear: 68% focused, so about a third shows), but a panel's face is the shell's,
often far thinner (Clear: 10%). `panel_edge` (percent) is the share of the bend offset and rim a
panel's `SLook::edge` keeps, so the same settings read the same on both. mars-core works it out
from the panels' ground and the Clear preset's focused opacity, the numbers it owns
(`panel_edge` in `core/daemon/src/modules/windows/glass.rs`), and writes it to settings.toml
beside the ground; window-choices.lua passes it on. A face as opaque as that window's or more
(Frosted) keeps the full edge, as does a file with none (the Lua then passes 100).

`createHooks` at load finds and hooks every function once, so a function that can't be hooked
fails the load, then unhooks them again unless an option is on. `syncHooks` runs on
`Event::bus()->m_events.config.props_refreshed`: a config reload schedules a `REFRESH_ALL`, and every
`hl.config` at run time (the Settings app's `hyprctl eval dofile`) schedules a refresh through
`isDynamicParse` even when the value has no refresh bits (`LuaBindingsConfigRules.cpp`,
`PropRefresher.cpp`). The refresh runs from the event loop, never mid-frame. While both sets are
all zero/false no hook is in; the shader stays compiled. A change of any number damages every
monitor, since the options alone redraw nothing. Each `hook()` takes 64 B of trampoline Hyprland
never frees (`getAddressForTrampo`), so hooks go in and out only when the on/off state flips.

## Background-effect regions: one lens per card

A surface with an ext-background-effect blur region (`CWLSurface::m_hasBackgroundEffect`,
`m_blurRegion`, surface-local logical px) gets its backdrop drawn over the whole surface box with the
surface's rounding (0 for a layer) and clipped to the region (`renderTextureWithBlurInternal`: the
region scaled by the monitor scale, moved to the box, render modifiers applied). A shell panel's
surface is far bigger than its card, so drawn whole the lens would bend and rim the invisible box.

`onBlurTexture` splits the region into its connected parts (`region.cpp`) and arms one
`SCardDraw` per part, placed as Hyprland places the region. The shell's `BlurArea::addTo`
(`src/mars-shell/ui/src/shell/blurarea.cpp`) sends a card as `ceil(radius)` 1-px rows top and
bottom, inset along `corners::rowInset`, then one body rect. Pixman coalesces rows whose insets
round to 0 into the body, so the row count is not the radius: `fitCorner` tries radii from the
number of inset rows up, in 0.25 px steps, predicts the rounded insets with the shell's
`corners::power` (`decoration:rounding_power`, which mars-theme sets from the same
`theme/corners.toml` power, eased to 2 from 0.75 of half the shorter side), and takes the middle of
the best-matching run. Results are cached per surface by the region's rects (16 entries). A card
covering the whole surface keeps the surface's own rounding when that is rounder (a window that
sends its whole box). The armed draw then draws the lens once per card: box, radius and power of
the card, UVs interpolated from the surface's, clipped to Hyprland's clip (the region) and the
card's box. Surfaces without a region draw whole, as before.

Damage needs nothing new: inside a live-blurred element's box, damage goes through
`expandBlurDamage`, which already grows by the reach, and outside it `onPass` adds the glass within
reach. A card's edge is never nearer to the outside than its surface's.

A layer's card side is open when the card reaches the layer's own edge and Hyprland placed that
edge of the layer on its monitor's edge (the bar's top and ends): the shader leaves that side out
of the edge distance (`uOpen`), so it gets no rim and no bend, as nothing lies beyond it. It is
read from the layer's placed geometry, not from where the drawn box lands (a window captured alone
fills its buffer, a window can touch the seam between two monitors: both keep their edges), nor
from its anchor and margins (exclusive zones and reserved areas move a layer off the edge).
A layer blurred whole (no region, such as one blurred by a layer rule) is drawn as one card of its
whole box, so it gets open sides too.

## No panel blur strength

A separate blur strength for panels is left out. Kawase reads `decoration:blur:size` and `passes`
from static `CConfigValue`s inside `blurGL`; the only per-draw input is `strength`, which Hyprland
fills with the element's alpha and which scales the radius but not the passes. The precomputed
blur (`new_optimizations`, `xray`) is one texture per monitor, and `expandBlurDamage` is global.
Panels at their own strength would need config values written mid-frame or a faked alpha.

## Left plain

The plain draw is Hyprland's own blur at the same alpha, so the look loses the lens (bend, darken
range, rim) there but is never darker or brighter than stock.

- `forceBlurBlend` draws of a window whose transformers change its geometry (wobble, motion blur,
  any that scales or turns it). In 0.57.2 these draws are only windows under a window transformer
  (`ElementRenderer.cpp` `drawTransformedWindow`; fadeouts never set `forceBlend`, and a closing
  window's backdrop is a blurred rect, which gets the lens): the window and its decorations are
  drawn into a canvas, a white rect of the window's box (`blurBox`, monitor px, rounded at
  `blurRound` = rounding - 1) into a matte canvas, both go through the transformers, and one
  `renderTexture` of the canvas (box = the canvas, the window's whole bounding box plus 1 logical
  px, so not the blur box) with `forceBlurBlend` and `blurAlphaMatte` goes straight to
  `renderTextureInternal`, whose surface shader adds `blurredBG * (1 - window alpha) * matte * blurA`.
  `blurredBG` is the precomputed or live blur as for any surface (`drawTex`, live with no shape).
  A transformed matte has no box and corner to bend around, so that glass goes plain for the length
  of the animation.

  Geometry-preserving transformers keep the lens (mars-resize's morph). `drawTransformedWindow`
  arms `g_matte` when the element blurs, is neither standalone nor a snapshot, has no motion blur,
  its `transformedBox` equals its `currentBox`, and every stage of the transformers' `plan` keeps
  its extents and allocates no output buffer (so each returns the buffer it was given, the matte
  untouched). Its matte draw then becomes the lens over `blurBox` with `blurRound` and
  `blurRoundingPower`, clipped to the canvas box, the damage and the clips, sampling `blurredBG` at
  the modified box over its size (as the shader's `resolveBlurUV`), and then the original draw with
  `blur`, `forceBlurBlend` and `blurAlphaMatte` cleared, so the canvas lands over the lens. With
  premultiplied blending that is the stock result term for term, and the lens's own rounding cut is
  the matte's (same box, radius, power, `rounding.glsl`), so nothing shows outside the rounded box.
  The backdrop is drawn as the settled window's own (`drawSurface` →
  `renderTextureWithBlurInternal`), not at the matte's `blurA` alone: alpha `blurA`, times the
  window's alpha and alpha modifier when `decoration:blur:ignore_opacity` is off, times the main
  surface's `m_overallOpacity`; `currentWindow` is the owner during the lens draw, so the dim tint
  and the rim's focus are the window's.
- `render:use_shader_blur_blend` (off by default): the same in-shader mix for every surface.
- A screen shader (`ctx.m_gl.applyFinalShader`).
- A draw the stock path would colour-manage (its `skipCM` test, repeated; `m_cmSupported` is
  private, so where CM is unsupported the lens gives way too).
- `decoration:blur:variant` acrylic (8) bends and rims the backdrop itself (`acrylic:refraction`):
  don't combine it with this plugin, the two lenses stack.

## The mirror texture

A framebuffer can carry a second attachment, the unmodified copy a mirror or a screencast reads
(`OpenGL.cpp` `begin`: `enableMirror` when `needsUnmodifiedCopy()` and not a fake frame), and
every stock shader is then built with `USE_MIRROR` and writes location 1 too
(`globalFeatures`). `CMonitor::needsUnmodifiedCopy` (0.57.2 `Monitor.cpp`) is true with
`render:keep_unmodified_copy = 1`, or on a PQ/HLG (HDR) output whose SDR luminance, brightness or
saturation is changed, when `keep_unmodified_copy = 2` or the output is mirrored or screenshared
(`needsACopyFB`). So screencasts hit it, on such HDR outputs. The lens is compiled twice, with
`MIRROR` 0 and 1, and `writesMirror` (the `globalFeatures` test) picks the program. Without colour
management the stock surface shader writes the same colour to both outputs, so the mirror program
does too and the recording shows the lens.

## 0.57 quirks

- `hl.plugin.mars_glass` only exists once a Lua function is registered under it
  (`registerPluginLuaFunctionInState`); `look()` and `status()` are both there.
- Integer options refuse a Lua float (`60.0`): `CLuaConfigInt::parse` takes only integers and
  booleans.
- `renderRect` tail-jumps into `renderRectWithBlurInternal`; `renderTexture` calls both
  internals with real calls (checked in 0.57.2's binary), so hooking the internals catches every draw.
- The bend's normal comes from the edge rounded with radius `max(r, band width)`, so it turns
  smoothly at a tight corner instead of creasing on the diagonal; the distance and the cut use
  the real radius.
- Load: the shader is compiled first; if it fails the load throws, so the options and
  `hl.plugin.mars_glass` never exist and `window-choices.lua` keeps Hyprland's own blur
  darkening (it zeroes that squeeze only while `hl.get_loaded_plugins()` lists the plugin).
  A throw later in `PLUGIN_INIT` runs the same `teardown` as `PLUGIN_EXIT` before rethrowing:
  Hyprland ejects a plugin that threw without calling `PLUGIN_EXIT` (`PluginSystem.cpp`).
- Unload (`teardown`): the options listener goes first, so no refresh can hook back in, then
  the hooks (the draw hook last, so an armed draw always finds it) and the unblurred copies, the
  Lua function if it was registered, and the shader with the EGL context current. The plugin adds no pass elements, so
  nothing of its code outlives the unhook.
