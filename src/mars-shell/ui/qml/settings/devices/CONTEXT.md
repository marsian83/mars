# qml/settings/devices

The Devices pages of Settings (the rest of Settings: ../CONTEXT.md). Facts the code can't show:

## Camera

- Everything goes through core's `camera` topic and commands (core/INTERFACE.md); a dev core
  answers `denied`, which shows in the line under the preview. The page shows nothing but the
  preview until the topic has `ranges`.
- Everything on the page is about the selected camera (`camera.selected`). With more than one
  camera a `Segmented` picks it (`camera.select`); own presets are shared, everything else
  (values, the switches) is that camera's own. Effects (`camera.set {effects}`) is the look, Low
  light and Auto framing together, run in that camera's stream for every app.
- With no selected camera (none connected, or `camera.service` false: core can't reach the
  service) the page is the shared `EmptyState` and nothing else: every row would fail. With
  Effects off the stream passes the camera's picture through untouched, so the preset, the
  switches and Adjust are disabled (`enabled: false`, the shared
  faded look of rows, sliders, switches and pills) and Effects' sub line says so.
- The Mirror, Effects and Auto framing switches show the choice (`camera.flags`), never what
  runs: Auto framing keeps showing its choice while Effects is off, only disabled. What runs (the
  camera's `effects` and `framing`) disables rows and words the sub lines: Auto framing says why when it is `unavailable`, and then shows
  off, since it can't run whatever was chosen.
- The preview is `VideoCompare` on `VideoFeed`'s `camera:KEY` source (src/video/CONTEXT.md, "The
  camera preview"): left of the divider the camera alone, right of it with the look. It plays
  only while the page shows; holding it is what keeps the camera on, so leaving the page or
  closing Settings lets the camera go about 1.5 s later unless an app uses it. `CameraStage`
  (the preview and the preset row) is one item laid over both the main page and Adjust, which
  leave room for it (`head`, `SettingsSubpage.headRoom`): a preview per page would start its
  picture again on the way in.
- Until the preview shows a picture it says why on itself: the camera is off (with Turn On,
  `camera.switch`), it didn't start (its `engine` "failed": the service is trying it again), or
  it is starting. Which apps also use the selected camera is a note under the rows. The Inbox's
  viewfinder (`ComposeCamera`) uses the same words for off, didn't start and no service.
- Presets are `design/PresetRow` (../../design/CONTEXT.md). They hold only what Adjust shows; Low
  light, Mirror and Auto framing are no preset's, so picking one never flips the picture back.
- Low light is hidden for a linked phone: its own processing runs first, so the stream reduces no
  noise there. On a webcam it only reduces noise, so its words leave out the slower movement.
- Warmth and Shadows show only for a built-in camera on Intel's stack: the service hands them to
  that one's image processor, and nothing else reads them.
- Warmth lights no choice when its value is none of them.
- Sliders send `camera.set` while dragging through `SliderRow`'s `act` (one call in flight per
  row, the newest move next, the knob held until the topic has the newest value, values snapped
  to the range's `step`).
- One slider sets how light the picture is (Brightness, on the graphics chip, for every camera).
  The sensor's exposure went: whole steps, and only Intel's camera has it. Noise reduction and
  frame rate went into Low light, which core turns into both.
- Warmth is a `Segmented`, not a slider: 0 is the camera's auto white balance and any other value
  a fixed colour temperature (src/mars-camera/README.md), so the values next to 0 aren't close to
  it.

## Arrangement

- Everything follows core's `arrangement` topic (core/INTERFACE.md). Core publishes before it
  replies, so the page keeps no copy of its own; a switch holds its flip until the topic has it. The one exception is a dropped screen: it keeps the place it was dropped on
  until `arrangement.place` answers, then follows the topic like the rest.
- The picture is `ScreenStage` (qml/design) on a `Group`; the page passes `things` and hears
  `placed` and `madeMain`. Its scale fits the group of lit, unmirrored screens plus
  `arrangementAir` of the widest and tallest one, so a landing slot on any side is at least half in
  view; capped (`arrangementFitMost`) so a lone laptop is not drawn huge. A mirroring screen sits
  behind the main one, `mirrorOffset` down and right, dimmed, and moves with it.
- Tiles stay at their true scale, however small (a phone beside a large monitor): a tile too
  narrow for its own name wears it outside, at the first place clear of the other tiles (below,
  then above; centred, then flush with either edge), and its grab area is at least
  `arrangementGrabLeast` around it. A drawn floor was turned down: it would show a longer shared
  edge than the pointer really crosses.
- Zoom is the user's alone, never automatic: Ctrl+wheel or a pinch zooms about the pointer, a
  plain wheel or a drag on empty space pans while zoomed, and a double-click or the Fit button
  (shown only while zoomed) goes back to the whole picture.
- Tiles are keyed by the thing's id (a ListModel synced on each publish, as the wallpaper rows
  are), so a publish never remakes them and a newly plugged screen arrives on its own. A carry, a
  bar carry or an aim whose screen is gone is let go.
- Each lit screen and device in the picture is a Tab stop: Enter picks it. An arrow shows it on
  that side of all the others (`ScreenStage.beside`, the same `Snap` as a drag); nothing reaches core until
  Enter puts it down. Escape or leaving it takes it back.
  The hint line says which keys work while a tile has focus (`keysWords`).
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
- Brightness is the `display` topic's backlight for a thing with `backlight: true` (the panel),
  else its `monitors[connector]` (an outside monitor that answered over DDC; none, no slider),
  whose calls carry `screen: connector`. Opening the page sends `display.monitors_read`, so a
  level changed on the monitor's own buttons shows.
  Its slider sends `display.brightness` through `SliderRow`'s `act`, one call in flight: a call
  per move once queued every step of a drag behind a backlight write, so the level played the
  drag back after it ended and the 65th step failed with `busy`.
- The picked screen is kept by id; gone or turned off, the first lit external screen is picked,
  else the main one. One screen alone shows no ring and no hint.
- Phones and tablets are core's `devices` (every linked one nearby, with or without a pointer
  route), drawn in the same `ScreenStage` as tiles of their own kind (`ScreenTile.device` wears
  `DeviceOutline` fed the device's `screen` and `face`, as on every device surface), with the same drag, slot and springs. Their `Snap` lands against the lit screens and the other
  devices (they are magnets as well as obstacles); a screen's drag ignores devices. Only the
  carried tile moves: devices hanging from it stay where they are drawn, and core hangs each on
  what it touches once the carried one lands. A tile is sized
  from the device's logical size, so a turned tablet re-shapes on GLIDE as a resized screen does.
  The bar strip can't land on a device. Devices count in the fit, so they stay in view; with
  one screen and a device the hint line shows and the device has a ring when picked.
- A picked device shows its name, `detail`, "Use as display" when it can be one, and "Share
  pointer and keyboard" (`arrangement.device`). That switch is greyed (the shared disabled
  state of the row and `Switch`) while core says `pointer_able` is false, keeps showing the saved
  `pointer`, and `pointer_note` is its sub line. A "Bluetooth" row with the pair button shows
  when `can_pair` (`arrangement.pair_bluetooth`; the button's words are core's
  `pair_label`). A "Play its sound on this laptop" switch follows it when `bluetooth_paired`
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
- The page is about what is set once: which devices are paired, what each may do unasked, and what
  holds for all of them. Turning a device's camera, sound, microphone, screen or pointer on is the
  Devices panel's (and Arrangement's), and is left out here on purpose.
- Pictures (`screen`, `face`) come from the `arrangement` topic by device key: `paired` has the ones
  out of reach, `devices` the linked ones. `link.devices` is not followed: it is built only while
  the panel or shelf shows, and Settings, another process, has no say in `ui.shown`.
- `PhonesStage` holds one of three things: the devices (`DeviceStage`), the pairing card, or, with
  nothing paired, the invitation. The rows under it are the picked device's: the first one when the
  page opens (core puts linked ones first), and a newly paired one at once. They are built anew for
  each pick, so an answer still on its way never lands on another device's switch.
- `DeviceStage` sizes its cells so that about half a device always lies under the right-hand fade
  when they don't all fit, and comes to rest on whole cells so it stays that way: the cut device is
  what says the row scrolls. The scroll bar is always shown then, and thick enough to drag, since
  a mouse has no sideways scroll; the mouse wheel moves one device per notch.
- "Rescan nearby devices" (`link.look` without a key) shows only while some device is out of reach.
- "Direct Wi-Fi link" shows only while `wifi.can_host` (the card can be an access point). It words
  `link.group`'s "error" with the helper's reason. "starting" and
  "waiting" (Wi-Fi not connected yet) say nothing.
- The pairing card: left a stage (`pairStage`) with three faces that blur into each other
  (`BlurFade`): the pairing code, the setup network's Wi-Fi code, and the asking device
  (`DevicePortrait`: `DeviceOutline` from core's `asking.screen`, the fallback phone shape when the
  device told none, with a spinner, a check or a red mark). Right its words and buttons. Codes are
  `QrTile` on `paper` (black on white in both themes: phone cameras read light-on-dark codes
  badly); a stale code is covered by `QrTile.over` ("Expired", "A phone joined"). `QrTile` pads
  every code by at least `qrQuietModules` (4) modules, and spins while the code is made, which can
  take ~10 s (mars-link raises a Wi-Fi Direct group first).
- What the card says is worked out from core alone: `pairing.ended`, `asking` (and `answered`),
  and `setup` (a network up with no finished download is step 1, "A phone joined" once one is
  on it, with the download's progress; after a download the pairing code is step 2). Only the
  moment between pressing "Get the app first" and core's answer is the page's own (`setupAsk`, held
  until `setup` is up or the call fails). The countdown counts to `closes_at` once a second while
  shown.
- A device that scanned the code is named with Decline and Pair; nothing takes focus then, so a
  key pressed by habit never pairs a stranger. Core keeps a "paired" pairing published (it stops
  only the pairing window and setup network); the stage goes back to the devices `pairedHoldMs`
  after it reads "paired" and sends nothing.
- Leaving the page (another section) sends `link.cancel`; closing Settings needs nothing: core's
  link module calls it off when `settings.window` turns closed.

## Keyboard & Mouse

- Every choice saves and applies at once (`input.set`), as Windows' do; the page shows the `input`
  topic, which is what Hyprland has, so a choice shows once Hyprland has run its Lua part again.
  Sliders send on settle, never per move: each call rewrites settings.toml and reruns the Lua.
- Layouts send the whole list each time (add, remove, make first); core works out the switch key
  and the options. The first layout is the one in use at login.
- "Add layout…" opens `AddLayoutDialog`, which asks `input.layouts` the first time it opens and
  keeps the catalog until Settings closes; the search filters it by name or exact code. The first
  match is chosen, a click or ↑ ↓ in the search picks another, and `KeyLetters`
  (design/parts/settings) shows what its keys type (`input.letters`); Enter or Add adds it.
  Layouts already in use are not offered.
- What few people need is on "More keyboard settings" (`MoreKeyboardPage`); its row's sub line names
  only what is there on this machine.
- "Num Lock on at login" shows while the topic has `number_pad`, and a "Swap Alt and Super" group
  per keyboard in `keyboards`: for a connected one its own name, "Built-in keyboard" for a Mac's.
- Caps Lock's row hides while Caps Lock switches layouts (core drops its other use then).
- "Copilot key acts as" shows only while the topic has `copilot_key` (a key record, read by
  Hyprland). It shows `wanted`, what was asked, not `choice`, what the key does now: when they
  differ (mars-copilot not loaded, or it refused the key) the sub line says why, in the words
  Pointer uses for a missing plugin, and what the key does meanwhile: copilot-key.lua leaves it
  on dictation's binds, which open the Dictation window where dictation is `unsupported` (its service never
  runs there, and mars-dictate opens the window then). Dictation is left out
  of the choices while `dictate.setup` is `unsupported`, unless it is the one asked (then its
  `message` is the sub line): pick menus have no disabled choice with a reason. On a key that
  holds, Right Ctrl and Super say how to add Shift: the firmware holds Left Shift down itself, so
  the hand's press of it never arrives (mars-copilot's CONTEXT.md). `dictate.setup` is followed only while the
  row can show.
- "Copilot key" stands in its place while the topic has `copilot_watch`: there is no key record and
  the page can hear keys. It shows on keyboards without the key too (nothing can tell them apart), and
  says so. A press makes the record and the row above takes over; after one too slow for a record
  ("too_slow") it says what the key goes on doing. While the row asks for a press the page follows
  `input.copilot_press`, so that press starts no dictation; anywhere else in Settings it does. A Copilot key that doesn't send F23 with
  Super is never heard: the line stays as it is.
- `TouchpadRows` shows only while the topic's `has_touchpad`, `MouseRows` only while a mouse is
  connected (`has_mouse`); "Right-click by pressing" only for a `clickpad`, a touchpad with real
  buttons has a right one.
- Speeds read from the default the topic publishes (`sensitivity_default` and the two
  `*scroll_speed_default`, input-feel.lua's): Speed shows "Default" there and a signed percent
  either way; Scroll speed shows the factor over its default, so 100% is the default.

## Drivers

- Everything comes from core's `drivers` topic (core/daemon/src/modules/drivers/CONTEXT.md, the
  contract), followed only while the page is on screen: core reads nothing while no one follows.
  Cards, rows and buttons are made by index, so a republish (pacman's lock going away, the
  network coming back) never remakes a button mid-job.
- A device with a `card` is a `DriverCard` on top: its words and buttons are core's, and the page
  only carries out each button's `do`. The rest is one plain list, with the driver's name at the
  right: "In this computer" when nothing has a card, else "Also in this computer". Nothing here
  says that a part works, only what drives it.
- `again` asks to restart first, then `drivers.again`, then the restart, so a cancel changes
  nothing.
- While a device's change runs, its card shows the Store's stage words and only that button, with
  its ring; every other card's buttons wait.
- "Set up for your laptop" ("computer" on a desktop) lists `drivers.fixes`, the hardware fixes
  installed on this machine, in core's words. It only tells: Mars picks them, nothing is switched
  here. Without fixes there is no group.
- "Make a report…" (`DriverReport`) shows core's `drivers.report` before anything is copied.
- The topic, the change in flight and its `PlanFlow` are `DriverChanges`, and the card's
  buttons and Fingerprint's `DriverButton` start it, so Fingerprint's driver offer runs the same flow. The topic stays
  followed while a change runs, so a job's end is still matched to its choice by title. A job
  this page started is also known by its id (`PlanFlow.startedJob`): with its device unplugged
  mid-job its label leaves the topic, and the end is still handled, so `changing` ends and the
  other buttons free up.
- Installs, removes and going back go through the Store's own flow (`PlanFlow` in design/parts/store, `askWith` on
  `drivers.plan`): its plan sheet (always for an install, which is `system_first`), the password,
  then `store.job` on the button's `ProgressButton` with the Store's stage words
  (`Format.storeStage`). `store.job` is followed while the page is on screen, from a click until
  its job ends, and until a `store.dismiss` is answered, and the ask waits until it is followed.
  Following it is what keeps the Store's backend running without its window, so the page costs a
  `mars-store serve` while open.
- A driver job is a `store.job` with no `apps` whose `title` is a listed choice's `label` (core
  plans a change with the choice's title, which is the driver's label). That is how a job started
  before the page was made, or kept after its sheet was dismissed mid-`store.run`, still shows on
  its row and blocks other changes. Going back plans the same remove
  as its driver's, so such a job shows on that driver's card.
- The page hands every listed choice's label to `PlanFlow.jobTitles`; PlanFlow handles a driver
  job's end once (`ourJobEnded`): a failure, or a done job whose pacman hooks failed
  (`outcome.hook_errors`, a rebuilt initramfs or module: "The driver changed, but..." whether it
  installed or went back), shows in the page's banner; a restart or `.pacnew` files show in a
  note at the top until the next change; a cancel shows nothing; then it is dismissed.
  An ended job of the page's already there at a click is left to `askWith`'s own dismiss.
- Offline, an install is blocked with core's reason; a remove still works (it reads only
  pacman's local db), so Go back works offline.
- Firmware updates are the Store's alone (only the Store window may start one): the page shows
  one Firmware row while core's
  `store.firmware_waiting` has `count` above 0 (followed while the page is on screen), opening
  Store > Installed (`store.open {page: "installed"}`). No second list here.
