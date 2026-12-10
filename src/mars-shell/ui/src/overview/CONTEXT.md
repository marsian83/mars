# src/overview: live window pictures

The workspace overview's pictures: the capture helper (C) and its GPU
side. Windows are captured with ext-image-copy-capture on ext-foreign-toplevel-list
handles (the identifier is Hyprland's stableId), the screen once with the output source, into
GBM dmabufs that the scene graph shows through EGLImages. No pixels pass through the CPU.

## Threads

- `CaptureClient` is its own Wayland connection on a thread of its own (`LiveCapture` makes one
  per open and lets it go on close): its roundtrips and buffer work never hold the gui thread.
  Buffers, frames and gone windows come back as queued signals; releases go to it the same way.
- `LiveCapture` (gui thread) keeps per window the buffers, the frame held for the next tick and
  the frame shown. `LivePicture::updatePaintNode` (render thread, gui blocked in the sync) asks
  it for the shown buffer's texture and counts its use, so a buffer goes back to the compositor
  only once no picture draws it any more: the render loop has swapped every frame that read it
  by then (sync, render, swap run in turn on the render thread).
- Textures (EGLImage + GL texture) live in `DmabufTextures`, render thread only, cleared by a
  render job on close or when the window's scene graph goes. Only the OpenGL backend is handled
  (the ui's default).
- One window's capture can stop while the others run (`unwatch`): the client destroys its
  session and then signals `dropped`, so `LiveCapture` forgets the window's stream only after that
  session's last buffer signal, and a window watched again at once starts a clean one.
- Buffer ids are unique for the process, so a late signal of a closed overview can't touch the
  next one's buffers.

## One clock (the Hyprland 0.57 deadlock fix)

Hyprland fills a capture only when it redraws the screen, and then fills every capture
waiting. With nothing else moving the cards froze. So `LiveCapture` ticks `tickRate` times a
second: each tick shows the frames that came since the last one and bumps `beat`, which a
`FramePulse` pixel in the corner draws (two nearly transparent blacks), so the overview
commits and Hyprland redraws once per tick. A window asks for its next frame only when due:
`(ticks - 0.4) / tickRate` after its last one was ready, ticks being the tick rate over its own
rate (30 for the current workspace, 10 for the others), so the redraw of the tick it is due at
fills it and no earlier one. Three buffers per window: one shown, one held, one being filled.

## Decisions

- Every window's capture starts when the overview opens, the others' too.
- Shrinking: `picture.frag` averages up to 4x4 taps over a pixel's footprint when a picture is
  drawn at under 1/1.5 of its size (a live buffer has no mipmaps).
- No grim fallback: a window that can't be captured stays a plain card with its class.

## Pinch state and the grid

- `CardGrid` lays out with `mars_hypr::pinch::grid` (`src/hypr/plugins/shared/mars_hypr/pinch.hpp`),
  the same function the `mars-pinch` plugin draws its cards with.
- `PinchState` maps the plugin's `$XDG_RUNTIME_DIR/mars-pinch.state` read-only, at each
  gesture's start (`attach`: a `stat`, and a remap only when the file is a new one, after a
  plugin reload), never before the first pinch. `refresh(serial)` is one seqlock read with no
  allocation or syscall: `Waiting` while the plugin hasn't published that gesture yet or a
  write was in progress, `Replaced` when a newer gesture (or no file) holds it.
- The header is hidden-visibility like `Throw`'s, so `PinchState`, which holds an `SData`, is
  `Q_DECL_HIDDEN`; `Phase` mirrors `ePhase` by value.

