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

- `motion/motioncheck.cpp` (run by `tools/check`): what `Spring` does with Reduce motion on, off, and
  turned while it moves: how many frames, what it passes, how often it says `settled`. A project of
  its own with a small `Mars` module: a stand-in `Tokens` and the few parts it looks at.

## Lock veil

- `lock/lockcheck.cpp` (run by `tools/check`): `LockScreen` and `LockFace` as they are, everything they
  only draw or ask replaced by stand-ins (`Blank.qml` for the parts). It asks for the lock only once
  the veil is whole, a locked face never has an opacity under 1, and a swipe given up leaves no veil.
  A property the lock newly sets on a part has to be added to `Blank.qml`.

## Storage's rows

- `storage/storagecheck.cpp` (run by `tools/check`): `StorageFacts` as it is: while a hand is on the
  rows a new order waits, a row that is gone stands empty in its place, and the line about what grew
  neither comes nor goes; all of it follows when the hand leaves.

## A topic's list

- `topiclist/topiclistcheck.cpp` (run by `tools/check`): the real client and `Topic` against a stand-in
  core: `list` is announced once per message and only when rows changed, over snapshots in parts,
  every op, a resync, a lost link and a new name. `KeptRows` in the same check: a longer list under
  a new name and a fresh listing build only the new rows, and any list turns into any other.

## Liquid

- `liquidcheck.cpp`: the liquid's maths (src/motion/liquidmath.cpp, no Qt): untouched it stays
  exactly in place, it goes with the hand, a stroke the other way is its mirror, 60 Hz and 120 Hz
  carry about as far, a press moves outward, and it comes to rest:
  `c++ -O2 -std=c++20 -Isrc tests/liquidcheck.cpp src/motion/liquidmath.cpp -o LQ && ./LQ`.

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

## Choosing rows

- `rowchoicecheck.cpp`: `RowChoice` over a `RowModel`: where Shift ranges start (no click yet, a row
  chosen by path), the cursor when rows arrive, and what stays chosen while a folder is read again:
  `mkdir -p RC && for f in core/rowmodel design/rowchoice; do /usr/lib/qt6/moc -include
  QtQml/qqmlregistration.h -p $PWD/src/${f%/*} src/$f.h -o RC/${f#*/}.cpp; done && c++ -std=c++20 -fPIC -Isrc
  -Isrc/core $(pkg-config --cflags Qt6Qml Qt6Network) tests/rowchoicecheck.cpp
  src/design/rowchoice.cpp src/core/rowmodel.cpp src/core/patch.cpp RC/*.cpp $(pkg-config --libs
  Qt6Qml Qt6Network) -o RC/check && RC/check`.

## Corners (must stay exact)

- `cornercheck.py`: the blur region's corner rows (src/design/cornermath.cpp) against the
  shaders' corner (`round.frag` rendered offscreen, each row's uncovered width), both built with
  CMakeLists.txt's `corner_shape` and theme/corners.toml's `power`: `python3 -I tests/cornercheck.py`. Rows may differ by 1 px:
  the region is whole pixels, and the flattest row's area and its centre differ by more than half.

## App icons

- `placehistorycheck.cpp`: what counts as a move, what Back returns to, the bound.
  `dragpointercheck.cpp`: a target that appears under a still drag is entered, a leave ends once.
  `keydrivencheck.cpp`: Tab, and arrows or Enter outside a text field, turn `KeyDriven` on, a
  press or the wheel turns it off, only in its own window; `steered` tells each such key, not focus.
  Built as `rowchoicecheck`, each with only its own src/design file (and Qt6Quick for the last two,
  run with `QT_QPA_PLATFORM=offscreen`).
- `iconcheck.cpp`: what the judge (src/design/appiconjudge.cpp) decides for drawn shapes, and the
  pictures made from it: `c++ -O2 -std=c++20 -fPIC -DCORNER_POWER=4.0 -Isrc tests/iconcheck.cpp
  src/design/appiconjudge.cpp src/design/appiconpicture.cpp src/design/oklab.cpp
  $(pkg-config --cflags --libs Qt6Gui) -o IC && ./IC
  ../../../mars/.local/share/icons/hicolor/scalable/apps` (the folder of Mars's own icons, each of
  which must hold both inks).

## Saved look

- `savedlook/savedlookcheck.cpp` (run by `tools/check`): after a `SavedLookEngine` has loaded a QML
  type, the live engine's own item still passes a typed argument and an `as` cast. Its QML is always
  compiled, since interpreted QML passes even without the fix. It is a CMake project of its own:
  Qt writes the import path of every module in a project into all its programs, and a second module
  `Mars` in `ui/CMakeLists.txt` hides the real one from `mars-ui`.

## App removal

- `removal/removalcheck.cpp` (run by `tools/check`): the real `AppRemoval` and `PlanFlow` with
  stand-ins for core, the question and the sheets beside it. When the button turns (planning, the
  question open, agreed, cancelled, failed, a slow plan), that a second press asks nothing twice,
  and the question's words. A CMake project of its own, for the reason `savedlook` is one.

## Workspaces strip

- `workspaces/workspacescheck.cpp` (run by `tools/check`): the real `Workspaces`, `PillEdges` and
  `MarkHandover` over a real `RowModel`. In every frame of a switch, an interrupted one, a workspace
  that comes or goes and a new text size, each label is in the middle of its slot, worked out again in
  the check from the springs. How often a label is looked at does not grow with the frames. Its QML is compiled, as
  in the installed shell: compiled bindings follow less than interpreted ones do.

## Emoji table

- `emojitable/emojitablecheck.cpp` (run by `tools/check`): the real `EmojiTable` and `EmojiLayout`: no
  emoji becomes a property name (`qml/emoji/CONTEXT.md`), and a cell carries what the table knows.

## Row reveal

- `rowreveal/rowrevealcheck.cpp` (run by `tools/check`): the real `SettingsPage`, `RowReveal`,
  `RowFlash` and `PageKeys` with stand-ins for what they are laid out with. Which row flashes and for
  how long (not before the page and its list are still), where the keyboard lands (a row there at
  once, one that comes late, a heading, no such row; never away from where the person went), and
  what stops the search: a key that steers, a click; not a letter, a held key, nor focus that moves
  by itself. `arrive()` waits first: rows hidden and shown within one frame change no height.

## Preview cards

- `previewcards/previewcardscheck.cpp` (run by `tools/check`): the real `PreviewScreen` and
  `PreviewSection` of Settings > Theme with stand-ins for what they draw. No panel card while
  no panel is picked, a picked one at once with its size (`panelRect` frames it), turned to
  `following` after it is made, one picked while it is still being built is there at once, and all of
  them soon after the Settings preview's first frame.

## Panel logic

- `panels/panelscheck.py` (run by `tools/check`, needs no build): real panel files in one folder with
  stand-ins, run by Qt's `qmltestrunner` offscreen (`python3 -I tests/panels/panelscheck.py`, plus a
  test's name such as `Panels::test_NAME` for one). A new `tst_*.qml` there is found by itself; the
  files it looks at go in `LOOKED_AT`. A part that is only drawn is a copy of `Part.qml`
  (`DRAWN_ONLY`), one that is typed in or answers has a file of its own. `Concentric` can't be stood
  in for, since it is an attached type: a file that uses it can't be looked at here. A warning
  fails the test (`failOnWarning` in `init`, which a new `tst_*.qml` needs too), so a stand-in gives all that the
  files read. `Tokens` and `Format` are the real ones; `Shell` is C++, so its stand-in copies
  `fileUrl` and `localPath` for plain paths only.

## App surface

- `appsurface/appsurfacecheck.cpp` (run by `tools/check`): `AppSurface` as it is, with stand-ins
  (`standins/`) for the shell, launch and blur parts it calls, copied beside it so its includes find
  them. An `asynchronous` Loader in its window waits for frames with `incubatesInFrames` and is made
  at once without.

## Notification cards

- `notecards/notecardscheck.cpp` (run by `tools/check`): the real `Notifications`, `KeyedRows` and
  `RowModel` with a counting stand-in for `NoteCard`. How many cards one change of the history
  makes (one for a new note, none for a replaced one) and that they stand in the history's order,
  grouped. Also the real `NoteActions`: an open reply field follows its draft. A CMake project of
  its own, for the reason `savedlook` is one.
- `noteswipe/noteswipecheck.cpp` (run by `tools/check`): the real `NoteCard` and `Swipe`, dragged and
  scrolled, for what a swipe may dismiss. A property the card newly sets on a part has to be added to
  that part's stand-in.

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
