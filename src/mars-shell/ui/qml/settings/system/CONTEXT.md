# qml/settings/system

Settings pages under the System heading. Activity's notes are in `activity/CONTEXT.md`; Users,
About and Play are in `../CONTEXT.md`, About's Update History below.

- Update History (`UpdateHistory.qml`, core `history`, the undo points mars-undo keeps): About
  follows the topic; its hero's "Updated" line is the topic's `updated` (the last system
  update), and the Software facts call the deploy date "Mars updated" so the two don't read as
  one. The "Update History…" row opens the list, a `WindowDialog` as Arrangement's
  Advanced is. The words for every row, question and state live once in `UpdateHistoryState`,
  as `SecureBootState` does for Secure Boot. Rows come in core's order (newest first), kept per
  point number (`KeyOrder`), so a publish (pacman's lock, a re-read) never remakes a row under
  an open question and the confirm hands focus back to the row it came from. A row's button
  names `undoes`, the updates picking it undoes; the newest names its kind ("Undo Installing
  Steam…"), and a "Before you undid it" row names `redoes` ("Redo 2 Updates…"), whose question
  says what comes back. While an undo is armed (`undoing`) no row
  has a button, the "Before you undid it" point made for it (`undoing.before`) is left out, and
  `UndoingRow` (in About and the list) offers Restart Now (asked first with `Menu.confirm`, as
  Secure Boot's restart is; off while Don't Undo runs) and Don't Undo (`history.cancel`, no
  password). A `blocked` reason
  is one line and takes the buttons away. The question is `ConfirmDialog.askWithAlternative`:
  Undo and Restart sends `history.undo_to` and then `session.reboot`, At Next Restart only the
  first. At Next Restart is the default (Enter), and the words end with Restart Now's "Save
  your work first." The password ask is core's polkit agent; a refusal is core's line under
  the list.

- Lock & Sleep (`system/LockPage.qml`, core `idle`, INTERFACE 3.14a): core refuses steps out of
  order (dim, lock, screen off, sleep; never doesn't count). A step's list offers only times no
  sooner than the steps before it, and a pick sends the later steps along, raised to it, so
  raising the dim past the lock moves the lock too. A time saved outside the list (the defaults
  3 min 30 s and 4 min 10 s) is offered as well, so the row always names it. The Battery
  section shows only when the topic has `battery`; its lists hold only levels core takes.
- Date & Language (`system/RegionPage.qml`, core `region`, INTERFACE 3.25b): `region.read` when
  the page is made (and on reconnect) fills network time, which the topic doesn't carry until
  then. Time zone, Language and Formats each open into a search over a catalog fetched on first
  open and kept for the page's life; only the first `matchesShown` matches are made, so typing
  never makes hundreds of rows. A time zone or network time change may bring the password ask;
  a language change makes missing locales (seconds each), then brings the password ask, while
  its row stays busy.
- Firewall (`system/FirewallPage.qml`, core `firewall`, INTERFACE 3.25d): turning off or
  unblocking may bring the password ask; a refusal shows core's line and the switch goes back.
  While `changing` names keys, both switches wait and the named ones spin, whoever sent the
  change; Block all waits too while the firewall is off. A row's sub line carries core's
  `place` ("On the hotspot"). The allowances are read-only, `faded` while the firewall is off
  or Block all is on. Its Secure Boot row (core `secureboot`, INTERFACE 3.25g) shows where it
  `applies`, or while a read failed (`unavailable`: a first read that failed would otherwise hide
  it, so the page sends `secureboot.read` once when it opens and the topic shows that), between
  the switches and the allowances: the Welcome's row in a Settings frame
  (design/parts/secureboot). It lives here because this is Settings' security page
  (its search words name security); there is no page of its own for one row.
