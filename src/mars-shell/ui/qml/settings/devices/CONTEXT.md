# qml/settings/devices

The Devices pages of Settings (the rest of Settings: ../CONTEXT.md). Facts the code can't show:

## Camera

- Everything goes through core's `camera` topic and commands (core/INTERFACE.md); a dev core
  answers `denied`, which shows in the line under the preview. The page shows nothing but the
  preview until the topic has `ranges`.
- Everything on the page is about the selected camera (`camera.selected`). With more than one
  camera a `PillRow` at the top picks it (`camera.select`); presets are shared, everything else
  (values, frame rate, mirror, Effects) is that camera's own. Effects (`camera.set {effects}`) is
  the look and noise reduction together, run in that camera's stream for every app.
- With no selected camera (none connected, or `camera.service` false: core can't reach the
  service) the page is the shared `EmptyState` and nothing else: every row would fail. With
  Effects off the stream passes the camera's picture through untouched (only the frame rate
  applies: src/mars-camera), so Preset, Camera and Look are disabled (`enabled: false`, the shared
  faded look of rows, sliders, switches and pills) and Effects' sub line says so.
- The Mirror, Effects and Auto framing switches show the choice (`camera.flags`), never what
  runs: Auto framing keeps showing its choice while Effects is off, only disabled. What runs (the
  camera's `effects` and `framing`) disables rows and words the sub lines: Effects names Auto
  framing only while it runs, and Auto framing says why when it is `unavailable`, and then shows
  off, since it can't run whatever was chosen.
- The preview is `VideoCompare` on `VideoFeed`'s `camera:KEY` source (src/video/CONTEXT.md, "The
  camera preview"): left of the divider the camera alone, right of it with the look. It plays
  only while the page shows; holding it is what keeps the camera on, so leaving the page or
  closing Settings lets the camera go about 1.5 s later unless an app uses it. No pause, no
  buttons on it.
- The line under it says the camera is off (the camera key), or that it didn't start (its
  `engine` "failed": the service is trying it again), or which apps also use the selected camera
  (its `apps`), or "Starting the camera…" until the first frame, or a failed call. The Inbox's
  viewfinder (`ComposeCamera`) uses the same words for off, didn't start and no service.
- Preset and Warmth light no pill when the values match none (`PillRow.unchosenShowsNone`), and
  "Edited from …" shows only while there is a preset to name.
- Presets use `design/PresetRows` (Save as Preset row, Forget row, `pick`, `arrange`) as Sound's tuning presets do: built-ins and own ones in one reorderable `PillRow`
  (`camera.arrange`), "Save as Preset…" names the current values (`camera.save`, an `InlineEdit`
  that waits for core's answer: a built-in's name is refused), "Forget" asks in a Menu heading.
- Sliders send `camera.set` while dragging through `SliderRow`'s `act` (one call in flight per
  row, the newest move next, the knob held until the topic has the newest value, values snapped
  to the range's `step`).
- Mirror is no preset's: core keeps it apart (`camera.set {mirror}`), so picking a preset never
  flips the picture back. The stream turns it live, on both sides of the split.
- Groups follow where a setting runs: Camera (Intel's processing and the stream's noise
  reduction, both sides of the split) and Look (the GPU's `vapostproc`, the right side only). Warmth is pills, not a slider: 0 is the
  camera's auto white balance and any other value a fixed colour temperature
  (src/mars-camera/README.md), so the values next to 0 aren't close to it. Usage (the laptop's power only: the stream runs as another user, so its CPU and memory
  can't be read) shows while the selected camera is on.

## Arrangement

- Everything follows core's `arrangement` topic (core/INTERFACE.md). Core publishes before it
  replies, so the page keeps no copy of its own; a switch holds its flip until the topic has it. The one exception is a dropped screen: it keeps the place it was dropped on
  until `arrangement.place` answers, then follows the topic like the rest.
- The picture is `ScreenStage` (qml/design) on a `Group`; the page passes `things` and hears
  `placed` and `madeMain`. Its scale fits the group of lit, unmirrored screens plus
  `arrangementAir` of the widest and tallest one, so a landing slot on any side is at least half in
  view; capped (`arrangementFitMost`) so a lone laptop is not drawn huge. A mirroring screen sits
  behind the main one, `mirrorOffset` down and right, dimmed, and moves with it.
- Tiles are keyed by the thing's id (a ListModel synced on each publish, as the wallpaper rows
  are), so a publish never remakes them and a newly plugged screen arrives on its own. A carry, a
  bar carry or an aim whose screen is gone is let go.
- Where a dragged screen lands is `Snap` (src/arrangement): the prototype's rule, held to core's
  copy by `tests/snapcheck` over core's `snap.json`. The slot shows that landing while held; let
  go, the screen springs there on `ARRIVE` with the pointer's speed (as a `Reorder` drop does).
  There is no projection of the fling: the slot shown is where it goes.
- A tile is laid out at its place and drawn moved and scaled toward it (a `Scale` and a
  `Translate` on springs), so nothing is laid out per frame; a window resize jumps them.
- The bar strip is the top `barStripGrab` px of the main screen. Let go over an extended screen it
  sends `arrangement.main` and flies to that screen's top; a miss flies back to the main's.
- "Keep these settings?" is `ConfirmDialog`, opened when `trying` appears, its words following
  `left`; core ending the trial (Keep, the countdown) `withdraw()`s it, and once answered it stays
  shut until `trying` is gone (a countdown publish can still be on its way). Go back, Escape and a
  press outside answer it with `arrangement.revert` (`askWithAnswer`; an answer after the trial
  ended sends nothing). Advanced is a `WindowDialog` behind the cog.
- Brightness is the `display` topic's backlight, shown only for a thing with `backlight: true`.
  Its slider sends `display.brightness` through `SliderRow`'s `act`, one call in flight: a call
  per move once queued every step of a drag behind a backlight write, so the level played the
  drag back after it ended and the 65th step failed with `busy`.
- The picked screen is kept by id; gone or turned off, the first lit external screen is picked,
  else the main one. One screen alone shows no ring and no hint.
- Phones and tablets are core's `devices` (every linked one nearby, with or without a pointer
  route), drawn in the same `ScreenStage` as tiles of their own kind (`ScreenTile.device` wears
  `DeviceOutline` fed the device's `screen` and `face`, as on every device surface), with the same drag, slot and springs. Their `Snap` lands against the lit screens and the other
  devices (they are magnets as well as obstacles), leaving out the devices hanging from the
  carried one (found through each device's `beside`), as core does; a screen's drag ignores
  devices. Those descendants ride with the carried device: while it is held, thrown or landing,
  each one's springs are jumped to the carried tile's drawn spot plus its own offset, so they
  move in the same frame, lifted with it and drawn under it; when the ride ends they glide from
  where they were drawn to core's place. A tile is sized
  from the device's logical size, so a turned tablet re-shapes on GLIDE as a resized screen does.
  The bar strip can't land on a device. Devices count in the fit, so they stay in view; with
  one screen and a device the hint line shows and the device has a ring when picked.
- A picked device shows its name, `detail`, "Use as display" when it can be one, and "Share
  pointer and keyboard" (`arrangement.device`). That switch is greyed (the shared disabled
  state of the row and `Switch`) while core says `pointer_able` is false, keeps showing the saved
  `pointer`, and `pointer_note` is its sub line. A "Bluetooth" row with the pair button shows
  when `can_pair` (`arrangement.pair_bluetooth`; the button reads "Ask again" while
  `pair_asked`). A "Play its sound on this laptop" switch follows it when `bluetooth_paired`
  (`arrangement.device {id, bluetooth_audio}`, shows `bluetooth_audio`). All wording comes from
  core.
- Night Light (`NightLightGroup`) sits under the screen's groups and is the same for every
  screen: the `display` topic's `nightlight` (core display/CONTEXT.md, INTERFACE 3.10). The
  switch's sub is core's `stated` ("On until sunrise (06:18)", "Off"); greyed while the daemon
  isn't running (feature off in Activity), with a line saying so.
  Schedule, From and To hold their pick until the topic has it (`HeldPick`); From and To show
  only for Custom, in half hours (a saved off-grid time is added; each leaves out the other's time, as core
  refuses From = To), in `Format.timePattern`, so
  they follow `[clock] hours24`. Sunset to Sunrise is left out while `place_known` is false (a
  zone such as UTC), and a "Time zone" row opens Date & Language instead; chosen, its sub shows
  today's sun times and the zone's city, so a zone wider than its city's sun is visible.
  Warmth runs right = warmer (the slider's values are minus the kelvin) over the topic's
  `warmth_min`-`warmth_max` (core's accepted range, the one source): `preview` while a drag
  rests (`display.nightlight_preview`, the daemon holds it 2 s), saved on let-go.

## Phones & Tablets

- Everything follows core's `link` topic (core/INTERFACE.md 3.1j; mars-link is the service).
  Core publishes before it replies, so the page keeps no copy of its own. A refused call (a dev
  core's `denied`, mars-link not running) shows in the line under the title.
- `link.group` (the direct Wi-Fi group's state from mars-link's `GroupState`) shows one quiet row
  above "Pair a Phone or Tablet…", "Direct Wi-Fi link is off" with the helper's words under it,
  only while `group.state` is "error". "starting" and "waiting" (Wi-Fi not connected yet) say
  nothing, and the Devices panel never shows it.
- Pairing is a card that grows open under "Pair a Phone or Tablet…" (the row's `detail`, no
  chevron), once core's code is in; it stays made while it folds, drawing the last pairing it
  showed. Left a stage (`pairStage`) with three faces that blur into each other (`BlurFade`):
  the pairing code, the setup network's Wi-Fi code, and the asking device (`DevicePortrait`:
  `DeviceOutline` from core's `asking.screen`, the fallback phone shape when the device told
  none, with a spinner, a check or a red mark). Right its words and buttons. Codes are `QrTile`
  on `paper` (black on white in both themes: phone cameras read light-on-dark codes badly) at
  `qrScanTarget`; a stale code is covered by `QrTile.over` ("Expired", "A phone joined").
  `QrTile` pads every code by at least `qrQuietModules` (4) modules.
- What the card says is worked out from core alone: `pairing.ended`, `asking` (and `answered`),
  and `setup` (a network up with no finished download is step 1, "A phone joined" once one is
  on it, with the download's progress; after a download the pairing code is step 2). Only the
  moment between pressing "The phone doesn't have mars-link yet" and core's answer is the
  page's own (`setupAsk`, held until `setup` is up or the call fails). The countdown counts to
  `closes_at` once a second while shown.
- A device that scanned the code is named with Decline and Pair; nothing takes focus then, so a
  key pressed by habit never pairs a stranger. Core keeps a "paired" pairing published (it
  stops only the pairing window and setup network); the page folds the card `pairedHoldMs`
  after it reads "paired" (`pairedHold`, `livePairing` null from then) and sends nothing, so
  the "Pair a Phone or Tablet…" row is free again; the device is already at the top of the list (core lists
  the newest first). The row doesn't arrive with motion yet: `Arrive` around a `SettingsRow`
  breaks its group corners and dividers (they read the Column's `Positioner`).
- The row spins only after `pendingShownAfterMs`: making the code can take ~10 s (mars-link
  raises a Wi-Fi Direct group first), often it is quick.
- Leaving the page (another section) sends `link.cancel`; closing Settings needs nothing: core's
  link module calls it off when `settings.window` turns closed.
- Remove… asks in a Menu heading, as Camera's presets do. A row's dot is on while linked.
- A device's row opens (one at a time, `RowAccordion` as on Sounds) into its own settings:
  "Open shared links" (`link.open_links`, shows `opens_links`).

## Keyboard & Mouse

- Every choice saves and applies at once (`input.set`), as Windows' do; the page shows the `input`
  topic, which is what Hyprland has, so a choice shows once Hyprland has run its Lua part again.
  Sliders send on settle, never per move: each call rewrites settings.toml and reruns the Lua.
- Layouts send the whole list each time (add, remove, make first); core works out the switch key
  and the options. The first layout is the one in use at login.
- "Add layout…" opens `AddLayoutDialog`, which asks `input.layouts` the first time it opens and
  keeps the catalog until Settings closes; the search filters it by name or exact code, Enter
  takes the first match. Layouts already in use are not offered.
- Caps Lock's row hides while Caps Lock switches layouts (core drops its other use then).
- "Copilot key acts as" shows only while the topic has `copilot_key` (a key record, read by
  Hyprland). It shows `wanted`, what was asked, not `choice`, what the key does now: when they
  differ (mars-copilot not loaded, or it refused the key) the sub line says why, in the words
  Pointer uses for a missing plugin, and what the key does meanwhile: copilot-key.lua leaves it
  on dictation's binds, which do nothing where dictation is `unsupported`. Dictation is left out
  of the choices while `dictate.setup` is `unsupported`, unless it is the one asked (then its
  `message` is the sub line): pick menus have no disabled choice with a reason. `dictate.setup` is followed only while the
  row can show.
- Touchpad's rows show only while the topic's `has_touchpad`; Pointer speed is Hyprland's one
  speed for every pointer, the touchpad's too.
- Speeds read from the default the topic publishes (`sensitivity_default`, `scroll_speed_default`,
  input-feel.lua's): Pointer speed shows "Default" there and a signed percent either way; Scroll
  speed shows the factor over its default, so 100% is the default.

## Fingerprint

- Everything is core's `fingerprint` topic and commands (core/INTERFACE.md, `fingerprint`),
  followed with `fingerprint.events` only while the page is shown: following is what lets core
  start fprintd, and unfollowing ends an add in progress as `enrol_stop` does. The page shows
  nothing until `read`.
- The page is one `SlideStack` of two `FingerprintView`s: the list, or the adding view once the
  topic has an `enrol` (in from the right; back when `enrol` is null again, with no message,
  which is also what a core restart looks like). Core publishes `enrol` (`starting`) as soon as
  `fingerprint.enrol` arrives, so the click slides at once and "Try again" stays in place. A
  view builds only what it shows, and only while its side of the stack is visible: nothing of
  the adding view exists while the list shows, and the list is let go once the slide ends. The
  build happens on the click, never between a touch and its motion. `fingerprint.touched` goes
  to the view in front. The adding view keeps showing the last `enrol` while it slides out,
  and settles at once when a new run starts on its way back, so it never plays the last run's
  ending on its way in.
- The adding view's heading and message are the only words the ui adds (the progress
  guidance; core's `hint` replaces the message while set, failures are core's own words). They
  are `Enrolment`'s (design/parts/fingerprint), shared with the Welcome's fingerprint row; only
  the naming line is this view's.
  `starting` says "Getting the reader ready" only past `pendingShownAfterMs` (`Pending`), so a
  quick start shows no words; `authorizing` (fprintd's password sheet is up) asks for the
  password, the ring at rest. Past `ringEdgeShare` of the lit share it asks for the
  fingertip's edges, so a reader that doesn't say its touch count still gets there.
  `enrol.reading` gives the ring the reading look. Buttons go Cancel first, the primary last,
  as on every sheet and dialog. The view takes focus when made, so Escape never reaches the
  window's quit: it stops a run that can be stopped, ends a failed one, and while naming saves
  the default name (the print is saved already). Add and Try again are one `InFlight`, so a
  double click sends one `fingerprint.enrol`.
- Naming is in the adding view under the ring (`EnrolStage.naming`): `default_name` as the
  placeholder, core's `suggestions` as quiet buttons that fill the field. Save and Enter send
  `fingerprint.name` themselves through `Enrolment.save` (an empty field is
  `Enrolment.finishByDefault`: "", keeping the default). Field focus is
  taken a turn later (`Qt.callLater`): the naming block's `Grow` is enabled by the same phase
  change, and a disabled field can't take focus. On success the list flashes the new row
  (`SettingsPage.reveal`), as search does, and the list made after the run takes focus itself
  (the adding view had it) and hands it to that row once the row exists (rows are Enter/Space
  to open their menu; `SettingsRow` has no focus look anywhere yet). The row doesn't arrive with motion: `Arrive` around a
  `SettingsRow` breaks its group corners (as on Phones & Tablets).
- `fingerprint.enrol` calls core itself, as the Users dialogs do: a failed start is the adding
  view's to show, so only a refusal (`enrol` null by the reply) reaches the banner, and a
  `canceled` (Cancel, the lock) none.
- Every other command goes through the page's `run`, so a refusal is the page's banner (the field
  turns red, as Users' rename does) and a reply never reaches a row or view that is gone: the
  rename's `InlineEdit` is the page's, set on the row being renamed (the row unloading ends the
  edit); the naming reply is the page's `named` signal (`nameAnswered`). Rename and naming are
  separate reply things, so one's reply never clears the other's failure; a rename's leaves when
  the edit ends.
  The banner is about the last action only: leaving the page, starting an add, a rename or a
  remove clears it.
- A print's row opens a Menu at the click (design/CONTEXT.md, `clickedX`): Rename (`InlineEdit` on the row, Enter saves, Escape cancels; no
  password, nothing reaches fprintd) and Remove… (asked again in the Menu's own nested heading).
  The row spins while core lists its slot in `removing`. While anything is being removed, core
  refuses other removes, renames and adds, so rows, "Add a fingerprint" and Remove all
  are closed then. Remove all spins only for a remove-all the page sent (`removingAll`, until
  its reply), not when the last print goes from its own row. Rows are kept by slot
  (`KeyOrder`), so a republish never remakes a row mid-rename.
- The two switches send `fingerprint.set`. Core runs one at a time, so both are disabled while
  `changing` names anything, and the one changing spins and holds its flip (core may be
  waiting on an administrator's password), as Firewall's do; with no print both show the stored
  value, disabled, except that a stored-on administrator switch can still be turned off. `admin_prompts_unavailable` disables it and is its sub line.
- Reader states other than `ready` are one row ("Fingerprint reader") with core's state in
  words; `no-driver` adds the maker and USB id under it, where a driver offer can hang later.

## Drivers

- Everything comes from core's `drivers` topic (core/daemon/src/modules/drivers/CONTEXT.md, the
  contract), followed only while the page is on screen: core reads nothing while no one follows.
  Groups, devices and choices are made by index, so a republish (pacman's lock going away, the
  network coming back) never remakes a button mid-job.
- A device row opens into its choices (`RowAccordion`, one open at a time) only when it has any.
  Tags are `Chip`s beside the title, one style: In use, Recommended, Restart to use or to
  finish, Part of Mars. Recommended is core's `waits_to_be_chosen` (recommended, not installed,
  not unavailable); a closed row shows it or the restart its choices carry.
- Use, Install and Remove go through the Store's own flow (`PlanFlow` in design/parts/store, `askWith` on
  `drivers.plan`): its plan sheet (always for an install, which is `system_first`), the password,
  then `store.job` on the choice's `ProgressButton` with the Store's stage words
  (`Format.storeStage`). `store.job` is followed while the page is on screen, from a click until
  its job ends, and until a `store.dismiss` is answered, and the ask waits until it is followed.
  Following it is what keeps the Store's backend running without its window, so the page costs a
  `mars-store serve` while open.
- A driver job is a `store.job` with no `apps` whose `title` is a listed choice's `label` (core
  plans a change with the choice's title, which is the driver's label). That is how a job started
  before the page was made, or kept after its sheet was dismissed mid-`store.run`, still shows on
  its row and blocks other changes. Use on the built-in driver plans the same remove as its
  driver's Remove, so such a job shows on the driver's row.
- The page hands every listed choice's label to `PlanFlow.jobTitles`; PlanFlow handles a driver
  job's end once (`ourJobEnded`): a failure, or a done job whose pacman hooks failed
  (`outcome.hook_errors`, a rebuilt initramfs or module: "The driver changed, but..." whether it
  installed or went back), shows in the page's banner; a restart or `.pacnew` files show in a
  note under the summary until the next change; a cancel shows nothing; then it is dismissed.
  An ended job of the page's already there at a click is left to `askWith`'s own dismiss.
- Offline, an install is blocked with core's reason; a remove still works (it reads only
  pacman's local db), so Go back works offline.
- The trial row (Keep, Go back) shows while `trial` is set; Keep only while the trial's driver is
  bound (core refuses it otherwise). Both wait while a Keep is unanswered. Go back is the remove
  of the trial's packages, the same plan as Use on the built-in driver. While the mask is on (`off`) a note says why.
