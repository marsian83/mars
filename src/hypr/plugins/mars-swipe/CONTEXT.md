# mars-swipe: context for agents

What it does and its options: `README.md`. This file is about the swipe while Reduce
motion is on: `fade.cpp` keeps what is shown and puts everything back, `mix.cpp` draws it and leans on more
of Hyprland's insides than the rest.

## How the fade is drawn

A frame during the fade is, bottom to top: the workspace that is active, as Hyprland draws it; a copy
of that picture; the other workspace drawn whole over it; the copy again at `1 - shown`. That mixes two
finished pictures, so what both sides share stays as it is. Opacity on the two workspaces can't do
it: Hyprland draws the windows of both in one stacking order with the focused tiled window last, and
the focus changes when the fingers lift, so the picture jumps there whatever the opacities are.

`shown` is one number for everything: `m_delta / distance` under the fingers, `CLanding` after they
lift. The number in `marsswipe>>move` is the same one.

- **Both workspaces stand at offset 0 with full opacity between frames**, and only the drawing of a
  frame leaves the other one out (`m_forceRendering` off from `RENDER_BEGIN` to
  `RENDER_LAST_MOMENT`). A share or a screenshot blacks out a `no_screen_share` window where its
  workspace stands, after the frame. Parked off screen, the other workspace's hidden windows would
  be seen in a share.
- **The active workspace's opacity is one step below 1 while it has a full-screen window.** That keeps
  Hyprland from showing a game's buffer directly, which would skip drawing. It changes no pixel.
- **The next frame is asked for at `RENDER_POST`.** Damage added during `render.pre` belongs to the
  frame being drawn, and a landing then waits until something else draws.
- **The listeners and the picture exist only during a fade.** They go in `doLaterLock`: a listener may be
  running, and a landing that follows at once uses the picture again.
- **One fade at a time.** Fingers that come down during a landing take it up or end it, before the first
  movement: Hyprland then notes which workspaces are drawn and puts that back when the swipe ends.
- **It ends at once** when another workspace becomes active, the session is locked or the screen goes away
  (`onScreen`, asked before every frame).
- **No fade rather than a wrong one.** After an error, and on any Hyprland but the ones `MIX_CHECKED_ON`
  in the Makefile names, a swipe changes the workspace when the fingers lift, without a fade. The person
  is told nothing; the journal gets one line (`noMoreFades`). That the frame can be copied is asked
  before anything is added to it.
- **With a special workspace open on top nothing is drawn**, and the change shows when the fingers lift.
- **Around a full-screen window the bar is there for the whole swipe and goes at its end**, which is
  Hyprland's own handling of the layers during a swipe.
- **Toward a new, empty workspace a pinned window is drawn over the bar** where they overlap, until the
  fingers lift. Hyprland draws the layers of a workspace that doesn't exist in one go.
- **An input method's popup and a dragged icon fade out and back**, since only the active side has them.

## What it needs from Hyprland

`mix.cpp` is only built in for the Hyprland versions in `MIX_CHECKED_ON`. Before adding one:

1. Read the second table against that Hyprland's source.
2. Add it and run `make rig-test`: a private headless Hyprland and scripted fingers (`rig/run`). It checks that
   nothing stays behind after a fade, not how the fade looks.
3. Hold a swipe halfway and look: bar and wallpaper unchanged, both workspaces mixed. Do it again toward
   an empty workspace, over a full-screen game on a real screen, and in a share with a `no_screen_share`
   window on the other workspace, which must be black.

These break the build when they change:

| Used | For |
|---|---|
| `IHyprRenderer::renderWorkspace(ctx, workspace, now, WORKSPACE_WITH_SHELL)` (protected) | the other workspace with wallpaper, bar and pinned windows, whatever its offset. Made for sharing one workspace |
| `IHyprRenderer::renderAllClientsForWorkspace(ctx, monitor, nullptr, ...)`, `renderWindow` (protected) | a new workspace that doesn't exist yet: wallpaper and bar, then the pinned windows |
| `IPassElement::disableSimplification` | Hyprland otherwise skips what the second workspace covers, and the copy has holes |
| `CUnifiedWorkspaceSwipeGesture::setPreviewOffset` and `m_participants` | putting offsets back when a gesture is cancelled, and finding the other workspace |

These would go wrong without an error:

| Relied on | If it changes |
|---|---|
| `RENDER_BEGIN` before the workspaces are drawn, `RENDER_LAST_MOMENT` always after it, and `shouldRenderWindow` reading `CHLWorkspace::m_forceRendering` | both workspaces over each other |
| `WORKSPACE_WITH_SHELL` drawing the wallpaper, the bar and pinned windows | those fade too |
| `CScreenshareFrame::renderMonitor` placing its black boxes by `m_renderOffset` | hidden windows seen in a share |
| `CMonitor::isSolitaryBlocked` looking at the active workspace's `m_alpha` | no fade over a full-screen game: it stays on screen until the fingers lift |

Hyprland's own notices, its error bar and a software cursor are drawn once more on top, since the
picture under them is mixed.
