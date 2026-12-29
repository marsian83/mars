# Test rig

A private headless Hyprland for trying plugins. It never touches the live session: its own
`XDG_RUNTIME_DIR` (`/tmp/mars-rig-$UID`, or `RIG_RT`), its own instance signature, and every
process is stopped by pid.

```sh
make -C ../../mars-swipe                       # build the plugin(s) first
./rig start mars-swipe mars-shake              # Hyprland + HEADLESS-1, the theme wallpaper (swaybg), those plugins loaded
./rig start                                    # no plugin
./rig client n1                                # a client (foot) with class n1
./rig pointer < drag.txt                       # a scripted pointer, below
./rig h eval 'return hl.plugin.mars_hyprskeleton.list()'
./rig shot out.png                             # grim of HEADLESS-1
./rig record out.mkv 3                         # wf-recorder, every frame Hyprland draws, for 3 s
./rig stop
```

- A plugin is a folder name under `src/hypr/plugins` (`mars-swipe` loads `mars-swipe/mars-swipe.so`)
  or a path to a `.so` (a plugin's own test plugin: mars-copilot's scripted keyboard, run by
  `make -C ../../mars-copilot rig-test`). A `rig.lua` next to the `.so` is run after `hyprland.lua` (the plugin's own
  test window rules, say; `mars-hyprskeleton/rig.lua`).
- `RIG_SLOW=20 ./rig start ...` slows Hyprland's own animations 20x (a plugin's own clocks keep real time).
- `RIG_ANIM=0` turns animations off; `RIG_MODE=2880x1800 RIG_SCALE=1.6` sets HEADLESS-1.
- `RIG_FULLSCREEN=1` lets an app fill the screen by itself; without it such a request is ignored.
- Logs: `$(./rig dir)/hl.log` (Hyprland, debug on) and `$(./rig dir)/s2.log` (socket2 events, timestamped).
- Two rigs at once: give each its own `RIG_RT`.
- `RIG_HYPRLAND=PATH` runs another Hyprland than `/usr/bin/Hyprland`.
- `./failed-load [PLUGIN...]` loads each built plugin into a Hyprland whose own file was deleted, as
  mid-update: hooks fail there, and a failed init must not crash it.
- `rig pointer [W H]` runs `vptr`, a virtual pointer (wlr-virtual-pointer) in the rig's display, and
  feeds it stdin one line at a time. Coordinates are logical px of the whole layout, 0,0 at its
  top-left (HEADLESS-1's when it is alone); `W H` overrides the layout size the rig reads from
  `monitors`.

  | Line | Does |
  |---|---|
  | `a X Y` | move there at once |
  | `d` / `u` | left button down / up |
  | `dr` / `ur` | right button down / up |
  | `s MS` | wait |
  | `g X Y MS N` | glide from where it is to X,Y over MS ms in N even steps |
  | `r DX DY MS N` | move by DX,DY over MS ms in N even relative steps |
  | `f DY MS N LIFT` | scroll by DY as fingers on a touchpad, over MS ms in N steps; LIFT 1 lifts them at the end, 0 leaves them down |
  | `w N` | turn a mouse wheel N notches (down when positive) |

  A throw: `printf 'a 960 540\nd\ns 100\ng 1300 540 200 20\ng 1500 540 40 4\nu\n' | ./rig pointer`.
  Hyprland never counts a virtual pointer's motion, absolute or relative, as moved by hand, so
  mars-shake ignores it: try a shake with a scratch copy of the plugin that skips `movedByHand()`.
  Captures (grim, `rig record`) show Hyprland's cursor, never mars-shake's grown one.
- `vptr` is built on start from `vptr.c` and the vendored protocol (`wayland-scanner` makes `vp.h`
  and `vp.c`); all three outputs are gitignored.
- Why the shim: the headless backend has no allocator without a DRM device, so `aqrender.so`
  (built from `aqrender.c` on start, gitignored) hands it `/dev/dri/renderD128`; libseat and the DRM
  backend are disabled through the environment.
