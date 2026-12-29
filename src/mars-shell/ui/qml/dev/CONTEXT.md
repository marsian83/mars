# qml/dev

Dev only: nothing here is made unless the ui runs with `--dev` or `--gallery`.

## Drive

A test's hands on the panels, inside the process (`Hands`: no one's pointer or keyboard, no
compositor focus). Registered as the panel `hands`, so the dev core's front door reaches it:
`open hands VERB ARGS...`. Items are found by `objectName` in every registered panel's surfaces
(`contentItem`, and `surfaces` when a panel has more). `OBJ` may be `@PANEL`: whatever has the
keyboard in that panel's window (`key @calendar Left`). An app process (Settings) takes the
same words as `open apphands VERB ARGS...` through `AppHands` (it reads them off `core.front`),
searching its own window, dialogs included; there `@app` is whatever has the keyboard in it.

- `click OBJ [X Y]`, `rclick`, `ctrlclick`, `shiftclick`: a press and release; X Y in the item,
  default its middle.
- `long OBJ [MS]`: a long press. `hover OBJ [X Y]`, `leave OBJ`: the pointer rests there, or
  leaves the window.
- `drag OBJ X Y DX DY [STEPS] [MS] [HOLD]`: a press, STEPS moves (12) MS apart (0: all at once),
  HOLD ms held still, a release. `wheel OBJ N`: N notches, positive is down.
- `scroll OBJ DX DY [STEPS] [MS]`: two fingers on a touchpad at its middle, as QtWayland sends
  them (ScrollBegin, STEPS pixel moves MS apart, ScrollEnd); DX DY is the fingers' way.
  `pinch OBJ SCALE [STEPS] [MS]`: a touchpad pinch there (native zoom gestures).
- `type OBJ TEXT`, `key OBJ KEY [MODS]`, `focus OBJ`: input into a field, one key, or taking the
  keyboard inside its window.
- `shot OBJ PATH`: the item drawn into a PNG (grabToImage), also while the outputs are locked or
  hidden. A rig can write only in its own folder, so there it is `tools/rig shot [--app NAME] OBJ
  FILE.png`, which brings the picture out.
- `clip OBJ FOLDER [MS]`: for MS ms (2000), OBJ drawn into `FOLDER/00000.jpg`, `00001.jpg`...
  one after another as fast as grabs come back; each logs `hands: clip frame N T` (T when it
  was asked for) and the last `hands: clip done FOLDER`. `tools/rig clip` turns them into a
  video that keeps those times.
- `call PANEL FN [ARGS]`: a panel's function as a test's shortcut (`call osd present JSON`).
- `find OBJ`: logs where it is.
- `track OBJ [MS]`: for MS ms (3000), every frame of OBJ's window logs `hands: track OBJ T
  CONTENTY BAND ORIGINY CONTENTHEIGHT` (OBJ a Flickable, or an `Elastic` and its list; BAND is
  the rubber band's offset). Started before a `scroll`, it shows the list following the fingers and coasting.
- `typebench OBJ PANEL MS Q1|Q2|...`: types each query a key at a time every MS ms, then takes it
  back with Backspace. With `MARS_UI_TIMING=1` it logs `timing hands key T GEN` per key (GEN is
  PANEL's `gen` after it) and `timing hands done` (typing latency).

## Gallery

The design system on two cards, to look at and to measure. Opened like a panel (`toggle gallery`
at the dev core's front door, under the bar's logo) and driven by `open gallery WORD ...` while it
is open, since nobody's pointer or keyboard may be used for a test. An open while open is a
refresh: the gallery acts on its words.

- Left card: `menu`, `finish`, `fail`, `reset`, `pop`, `grow`, `sheet`, `lightbox`, `swipe`.
- Right card (the controls), through `Hands`: `focus NAME`, `select NAME`, `type TEXT [NAME]`,
  `key KEY [MODS] [NAME]`, `preedit TEXT [NAME]`, `commit TEXT [NAME]`. NAME is `hero`, `search`,
  `field`, `password`, `multi`, `inline`, `under`, or `active` (whatever has the keyboard now, as
  a real key would go).
- `swaps [slow|quick] [sent]`: every icon change (`parts/iconswaps`) turned over, close up and at a
  button's size, ten times slower with `slow`, the send arrow flying off with `sent`; `gallery.swaps` is the board to clip or shoot.
- `edit` / `save` / `cancel` (InlineEdit on the Password row), `popin [GAP]` (300 slows it down
  to watch), `slider V`, `switch`, `drag DX DY` (Detach, by its functions), `app` / `appclose`
  (the app window, closed as Hyprland closes it), `menukeys` then `choose` (a menu over a field,
  a choice, then `type x active` while it fades).
- `click NAME [X Y]`, `hold NAME X Y DX DY` (a drag): NAME is a part of the cards or a field's
  name (`shift` is the keypad's Shift key, which steps off, on, locked).

## The installer's hands

The installer window has no dev core, so nothing reaches `open hands`. A rig build started with
`MARS_INSTALLER_HANDS=1` reads Drive's words from standard input instead (`HandsFeed`, a line
per command), and `InstallerHands` registers `installer` (the window), `flow` (`InstallerFlow`),
`repairs` (`InstallerRepairFlow`) and `page` (the page shown): `call flow takeOver`, `call page
showLog`, `shot installerScreen FILE`. A repair task is reached with `call repairs start`, `call
repairs send {"kind":"unlock","disk":"ID"} repairActions` and `call repairs order
{"kind":"fix_startup"}` (a JSON word holds no spaces). Run it against `mars-installd --fixture`
with the rig's renderer settings (`OFFSCREEN` in `tools/rig`) and `DISPLAY` kept, or rounded
boxes are not drawn. It loads the built QML only: `MARS_UI_QML_DIR` leaves the window 0×0, so
rebuild after a QML edit.
