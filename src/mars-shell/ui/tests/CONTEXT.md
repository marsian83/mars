# ui/tests

Checks and measurements.

## Motion (must stay exact)

- `springcheck.cpp` + `springcheck.py`: the C++ maths (src/motion/springmath.cpp) against a
  reference spring stepper in `springcheck.py` (semi-implicit Euler in 4 ms sub-steps), curve by
  curve, for every spring in ui/feels.json. The C++ side gets the feels as arguments
  (`NAME RESPONSE DAMPING ...`) so it builds without Qt:
  `c++ -O2 -std=c++20 tests/springcheck.cpp src/motion/springmath.cpp -o SC && python3 -I
  tests/springcheck.py SC`. Each curve steps at 120 Hz and at 60 Hz, the first frame at 1/60 s,
  as the frame clock does; a line is overshoot %, settle ms, then the value at 50/100/200/300
  ms.
- `themecheck.py REPO_ROOT`: mars-theme's `spring_easing` (loaded from the repo's mars-theme)
  against the same reference stepper: the same CSS `linear()` easing for every spring.

## Arrangement snap (must stay exact)

- `snapcheck.cpp` + `snapcheck.py`: `Snap`'s maths (src/arrangement/snapmath.cpp, no Qt) against
  core's `core/daemon/tests/fixtures/arrangement/snap.json`, the same cases core's own copy is
  tested on, so the slot the page shows is where core keeps the screen:
  `c++ -O2 -std=c++20 -Isrc tests/snapcheck.cpp src/arrangement/snapmath.cpp -o SN && python3
  -I tests/snapcheck.py SN`. Never edit the fixture to make it pass.

## Columns view widths

- `columncheck.cpp`: `ColumnFit`'s maths (src/design/columnmath.cpp, no Qt): a fit is the
  longest name plus the row's room, a dragged width rounds to a pixel, both clamped between
  least and most:
  `c++ -O2 -std=c++20 -Isrc tests/columncheck.cpp src/design/columnmath.cpp -o CC && ./CC`.

## Corners (must stay exact)

- `cornercheck.py`: the blur region's corner rows (src/design/cornermath.cpp) against the
  shaders' corner (`round.frag` rendered offscreen, each row's uncovered width), both built with
  CMakeLists.txt's `corner_shape` and theme/corners.toml's `power`: `python3 -I tests/cornercheck.py`. Rows may differ by 1 px:
  the region is whole pixels, and the flattest row's area and its centre differ by more than half.

## App icons

- `iconcheck.cpp`: what the judge (src/design/appiconjudge.cpp) decides for drawn shapes, and the
  pictures made from it: `c++ -O2 -std=c++20 -fPIC -DCORNER_POWER=4.0 -Isrc tests/iconcheck.cpp
  src/design/appiconjudge.cpp src/design/appiconpicture.cpp src/design/oklab.cpp
  $(pkg-config --cflags --libs Qt6Gui) -o IC && ./IC
  ../../../mars/.local/share/icons/hicolor/scalable/apps` (the folder of Mars's own icons, each of
  which must hold both inks).

## Measurements (rerun when the host, PanelSlot or a panel's model changes)

- `panelmem.py`: smaps_rollup PSS and private (clean + dirty) at 1 s (bar only, before the warm
  panels are made) and 4 s (bar + warm), then each panel open / closed / released. Start it
  right after the ui. Private counts shared-library pages that no other process maps, so it
  moves with what else runs on the machine (another Qt Quick process shares Qt's pages):
  compare runs taken side by side, not against old numbers.
- `firstopen.py`: a panel's open time from the front-door datagram (as a key binding sends it)
  to two ends. *Mapped*: Hyprland's `openlayer>>mars-PANEL` event, the compositor has the first
  buffer. *Presented*: the ui's
  `timing PANEL present1` lines (wp_presentation, MARS_UI_TIMING=1); the earliest of them
  counts, because the compositor drops a first frame that a second replaced before the refresh.
  Cold rounds wait out the release (run the ui with MARS_UI_RELEASE_MS shorter than
  `--release-wait`). The OSD is opened by its event (a message pop-up) and closes by itself.
- `typinglat.py`: from a run of Drive's `typebench` (MARS_UI_TIMING=1), each key's time to the
  first presented frame carrying its `q<gen>` mark (the typed text) and `r<gen>` mark (core's
  rows for it).
