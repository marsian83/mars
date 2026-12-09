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

## Privacy (capture)

`privacy/Privacy` is the privacy indicator's panel: one `InUseRow` per app in core's `capture`
topic (icon, name or "An app", what it does with which share, Stop while `stoppable`), then
"Recently". The words are `Format.inUse*`, shared with the bar item's tooltip. The bar item
(`bar/PrivacyModule`) shows only while `apps` has a row; the glyph's colour is
`Tokens.inUseScreen`. Stop waits for core's answer and shows a refusal in the row's sub. The
camera and microphone are meant to join this item and panel as more kinds, not as items of
their own.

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
