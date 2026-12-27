# qml/settings/security

The Security pages of Settings (the rest of Settings: ../CONTEXT.md). Facts the code can't show:

- Lock & Sleep (`LockPage.qml`, core `idle`, INTERFACE 3.14a): core refuses steps out of
  order (dim, lock, screen off, sleep; never doesn't count), so a pick sends the others along:
  the later ones raised to it, the earlier ones lowered to it (`AwayTable.keptInOrder`). A time
  saved outside the list is offered as well, so the row always names it. The table has a column
  for each power source, the one in use lit, and one unnamed column on a machine without a
  battery. What keeps the computer awake (`AwakeRows`) is two different things: Stay Awake holds
  off everything and has a switch; a hold (`power.inhibitors`) holds off only sleep, and only
  whoever took it can let go.
- The preview (`LockPreview`) shows a sample count, never the real one, and today's wallpaper. It
  is not `LockFace` made small: at a preview's size the face's lines can't be read.
- Firewall (`FirewallPage.qml`, core `firewall`, INTERFACE 3.25d): every word about a row or a
  network is core's. A switch holds its flip while core works or a password ask is up, and goes
  back when refused, with core's line in the banner. The column in use (`inUse`) is lit for the
  networks joined now: both, on a trusted cable and a public Wi-Fi at once. There is no "other
  rules" list: a rule added in a terminal is a row like any other, because it is as reachable as
  one. "Everything is blocked" shows only on a machine where the old Block all was left on.
- Secure Boot (`SecureBootPage.qml`, core `secureboot`, INTERFACE 3.25g) is the Welcome's row in a
  Settings frame (design/parts/secureboot), on its own page because it has nothing to do with the
  network. The page is listed while core's `listed` says so; a first read that failed would
  otherwise hide it, so the page sends `secureboot.read` once when it opens.

## Users

- Everything is core's `users/all` (modules/users/CONTEXT.md) and applies at once; core refuses
  removing yourself or the last administrator, and the banner shows why.
- The page reads top down: your own card (`AccountHero`: a click on the picture or the name changes
  it), then everyone else, whose row opens on what an administrator can do to them (`OtherAccountRow`).
- "When the computer starts, show" is there only with two or more people who can sign in, and is an
  administrator's (`users.set_first`).
- Removing asks what becomes of their files, and keeps them unless told otherwise.
- The password dialogs (Change password, Set a new password, Add someone) call core themselves and show a failure in
  their own line, not the page banner: the banner sits behind the dialog's scrim, and a wrong
  password clears and refocuses its field. The passwords live only in the fields until sent,
  and are cleared when the dialog closes.
- Your picture's file keeps its path when it changes (accounts-daemon's copy), so after a pick
  the page adds a round number to the URL to load it again.
- A suggested user name is the first word of the full name, until the user name is typed in.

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
- A print's row opens a Menu at the click, or at its middle from the keyboard (design/CONTEXT.md, `clickedX`): Rename (`InlineEdit` on the row, Enter saves, Escape cancels; no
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
  words; `no-driver` adds the maker and USB id under it.
- A `no-driver` reader follows the `drivers` topic (through `DriverChanges`, as the Drivers page
  does) and looks for the device `usb:<the topic's usb>` in its `fingerprint` group. A choice of
  it with `install` is the offer: "A driver is available" with the same `DriverButton` as the
  Drivers page, and a row that opens Settings > Drivers. `store.job` is followed only while an
  offer shows or a change runs, so an unsupported reader with nothing to offer starts no Store
  backend.
