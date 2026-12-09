# qml/settings/system

Settings pages under the System heading. Activity's notes are in `activity/CONTEXT.md`; Users,
About and Play are in `../CONTEXT.md`.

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
