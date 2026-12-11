# Wi-Fi, VPN, Claude, Dictation panels

## What core gives

- Wi-Fi reads `wifi`, `wifi.networks`, `wifi.saved`, `wifi.link` and the `prompts` list (a
  `wifi.passphrase` prompt is answered under its network's row with `prompt.answer`). The
  details page adds `wifi.details` to `ui.shown`, because core polls the link every 2 s only
  then; the hotspot page adds `wifi.hotspot` for the same reason (core polls the devices then).
- While the panel is open and a saved network is the chosen detail, the panel subscribes
  `wifi.settings/KNOWN` (the saved row's id, percent-encoded), so a revisit has its answer at
  once: core asks the root helper for its status only then. Until `ready` only Private Address
  stands in, off (no switch): it is the one row every saved network has once the helper is set
  up. The rest come when the answer does: Password and Show QR Code for a network with a
  password, the Configure rows (and the Addresses header off the joined network) when the
  addresses are Mars's (`managed`). The saved password comes only in the
  `wifi.password` reply (an admin's password each time); the page keeps it and its QR until the
  page is left, the panel closes or the saved network shown changes, and a reply that comes
  after that is dropped. Fetching it and showing it are apart: the QR can be up behind dots.
  The row that asked for it (Password or Show QR Code) spins while it comes.
- The `ip` and `dns` pages are drafts on one `WifiAddressPage` (Automatic/Manual, Save, the
  refusal line; the manual rows are its slot): `start()` on entering fills them (the saved
  manual values, else the joined link's), and until the person changes something the draft
  follows `wifi.settings` (so Save never turns on by itself); once they have, it stays theirs.
  Save sends the whole setting, and the helper alone judges the addresses, so its refusal is
  shown as it comes (every code but `denied`, through `WifiCard.replyShowing`, the same rule
  as the panel's own line). Editing clears the refusal. A reply from an earlier visit is
  dropped. The link gives no subnet mask, so a first manual setup types it. How many DNS
  servers fit is `dns.max` from core, not a token.
- The hotspot page binds to the full `hotspot` state of INTERFACE 3.7 (`wifi.hotspot` only for a
  core without it). The doorbell (a notification per waiting device, Allow/Block) is core's.
  A hotspot name edit waits for core's answer (`InlineEdit.commit` returns null, then
  `resolve(why)`), because validation lives in core.
- VPN keeps two things locally while a command is out: the place being
  connected to (or "" while disconnecting) and the kill switch's wanted state. After the reply
  every line is core's again. "Add Servers…" closes the panel and calls `vpn.import {}`
  without paths: core opens the portal's file chooser, since a picker opened from an
  overlay layer would be hidden behind it.
- The Claude pop-up only shows when core publishes `claude.popup`. Core decides when (covered,
  fullscreen, already asking at start); the ui only draws the rows it names.
- The dictation pill's state machine, timers and the level's noise floor are core's
  (`dictate.pill`, `dictate.level`); the springs and the painting are `design/parts/voice/VoicePill.qml`.
- The Dictation window binds to `dictate.history` (rows carry `day`, `sub`, `icons`),
  `dictate.words`, `dictate.snippets` and `dictate.settings`.
- Its Settings tab opens with GPU support (`dictate/GpuSupport.qml`) while
  `dictate.setup.gpu_support` is set: Install is a PlanFlow with `jobTitles: ["GPU support"]`;
  core sees the packages arrive and runs the setup itself, so the window sends nothing after
  the job. `failed` offers Try Again (`dictate.set_up_gpu`). Its flow is `seeing` only while the
  Settings tab is current in a shown, ready window.

## Quirks kept on purpose

- A wrong Wi-Fi password is reported through the prompt's `note`, shown in red under the
  field, not as a row error.
- The VPN panel's pages all take the main page's height, so the card never resizes.
- The Claude panel never sends `claude.later` on open: core sees `claude` in `ui.shown`.

- Wi-Fi: `Wifi` is the popover (opening, closing, Escape); `WifiCard` holds the state, the
  pages and their actions, so the Settings preview shows the same card. `following` gates its
  topics as `inUse` did.

## Devices (mars-link)

The Devices panel, its bar icon and the drag-to-send shelf: `devices/CONTEXT.md`.

## Privacy (camera, microphone, capture)

`privacy/Privacy` is the privacy indicator's panel: the cameras' users (`CameraUse`, core's
`camera.in_use`), then the microphones' (`MicrophoneUse`, core's `audio.in_use`, with a
Microphone switch that mutes the default microphone and every one an app reads:
`audio.microphones`), then
the screen's (core's `capture`: icon, name or "An app", what it does with
which share, Stop while `stoppable`), then "Recently", every kind by time. The words are
`Format.inUse*`, `Format.cameraDoing` and `Format.microphoneDoing`, shared with the bar item's tooltip. The bar item
(`bar/PrivacyModule`) shows only while any of the three topics has an app, with a glyph per kind
(camera, microphone, screen), each its own colour (`Tokens.inUseCamera`, `inUseMicrophone`,
`inUseScreen`). Which glyphs show is held by `InUseShown`, shared with the lock's `LockPrivacy`:
it follows the kinds in use and keeps the last ones while the item leaves, so a closing item
doesn't empty first. The same button (`bar/PrivacyButton`) is
`bar/PrivacyCorner`, an overlay in the top right corner for when the bar is hidden or something
fullscreen covers it, so nothing hides the indicator. It knows of a fullscreen window only on the
focused screen; on any other the focused screen's bar shows the indicator.

- The preview runs only while an app reads the camera and the panel is open: it holds the camera
  on itself, so left running it would keep on a camera nobody else uses any more.
- Effects and Auto framing set the selected camera (`camera.set`), so they show only when that is
  the one being read.
- The Camera and Microphone switches stay for as long as the panel is open once that kind was
  listed, so it can be turned back on where it was turned off.
- Following `camera` makes core sample the power every 2 s, so only the open panel does; the bar
  and the lock follow `camera.in_use`, which costs nothing while no camera is read.

## File jobs (fileops)

`fileops/FileJobs` is the bar's panel of running copies, moves and deletes; `JobRow` and
`JobList` are shared with the explorer's details menu, so a job reads the same in both. A row
is a `SettingsRow` like the Devices panel's transfers: names, route, `ProgressLine`, amount and
time left (`eta` from core, never guessed). Its buttons are the row's `actions` from core
(the row offers nothing core would refuse): Pause/Resume and Stop glyphs, Start Now, and on an
ended row Try Again (`retry`) or Continue (`continue`) plus a close glyph for `dismiss` or
`discard`. Retry and Continue disable the row's buttons until core answers (the row stays
until admission does) and show a refusal in red in the sub. An ended row that waits for the
user (its `outcome` is not empty) stays listed: the sub is core's `outcome` lines (orange, red
when `failed`) and below it the first three problems as “name”: msg, then "and N more". The
bar icon stays while `fileops.summary.troubled` > 0 and is orange while any wait (tooltip
"N file jobs ended with problems" once nothing runs); core's end notification's Show opens this panel.
Rows come from the topic's `rows` model and a `shows` test hides the rest, so a row and its
close button stay the same item while the counters tick (a filtered `list` would remake them
every update and lose a press).
