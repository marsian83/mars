# mars-store

`mars-store serve` answers mars-core's `store` module over the child wire (contract:
`INTERFACE.md` §3.1w). `mars-store check` is the background half, run by
`mars-store-check.timer` (a few minutes after login, then every 12 hours) with no window and no
core.

## Driver catalog (`check`)

- `check` downloads the driver catalog (`../drivercat/CONTEXT.md`) when
  `$XDG_STATE_HOME/mars/store/drivers-v1.toml` is missing, over a day old or dated in the future
  (clock skew): a few KB, at most 1 MiB, checked by the lenient reader core uses before it
  replaces the copy (a `.part` file renamed over it, removed when that fails). Identical bytes
  are not rewritten, only re-stamped. A refused or failed download keeps the old copy, and so
  does one whose `serial` is below that copy's, or the same with other bytes (when the copy
  reads at all: a changed catalog always carries a new serial); offline is not a failure of the
  unit. The download goes through `mars_fetch::http::Http`, so tests
  hand it a fake.
- It is the only thing that downloads it: Settings > Drivers reads whichever copy is there and
  never starts a download.

## Update notification (`check`)

- `check` asks core for one notification, "A Mars update is ready" (`store.update_waiting`), when
  an update waits and 7 days have passed since both the last one (the time of
  `$XDG_STATE_HOME/mars/store/update-notice`) and the last system upgrade that completed
  (pacman's log). Nothing else says an update waits: there is no icon in the bar, and only
  Settings > Drivers says that firmware updates are ready (`store.firmware_waiting`).
  An installed machine reads one fixed day of Arch, so its updates come when Mars ships, and a
  weekly limit keeps even frequent releases quiet. AUR packages are never counted.
- An urgent release doesn't wait for the 7 days: each one is told once as soon as a check sees
  it ("An important Mars update is ready"), then weekly like the rest. Its mark is the
  `mars-urgent=VERSION` that `mars-system` provides in the package list, the last release tagged
  urgent (`docs/RELEASES.md`). Later releases carry it on, so a machine that skipped the urgent
  one still hears of it. The file above holds what was last told urgent (below). Every check downloads
  the lists, as that is where the mark is.
- What waits is the Installed page's own list (`PackageDbs::updates`), so the page a click opens
  always shows it. Not pacman's `-Sup`: it fails when an update can't be worked out (an AUR
  package that needs an old library), which would keep the user from ever hearing of it, and it
  counts replacements, which the page doesn't list.
- Nothing is said while pacman runs (`db.lck`), looked at after the lists downloaded.
- The timer is by the clock (`OnCalendar`): `OnUnitActiveSec` stands still while the machine
  sleeps, which on a laptop stretches 12 hours to days.
- A machine that never upgraded is told at once: its packages are as old as its ISO.
- Offline or with no core running, nothing is remembered and the next check tries again.
- Firmware joins the same notification, never a second one. After the lists, `check` reads fwupd
  once (`firmware::read_and_recorded`: the watch's own read, no watch; never in the live
  session): what waits is the summary's `count` (`Firmware::waiting`: Skipped releases and rows
  no one can fix soon left out). fwupd not installed or not startable is no firmware waiting; a
  read that fails or times out is not known, never a failure of the check. Only firmware waiting
  is "A firmware update is ready" (`firmware_only`); packages and firmware together read as a
  Mars update. pacman's last upgrade holds back only a notice about packages: it says nothing of
  firmware.
- An urgent firmware release (`Release::is_urgent`, as its row says) is told at once, like
  `mars-urgent`. The posted file holds one mark per line: the urgent release version,
  `firmware<TAB>DEVICE<TAB>VERSION` for each urgent firmware release, and `wording<TAB>
  firmware_only` when that was the wording (a file from before firmware counted holds only the
  version, which still reads, and no wording line: it was about packages). An urgent mark not
  in the file is news; one that left (installed) is not. A change of wording is not news: it
  waits for the week like any notice, so each upgrade with firmware left waiting adds no toast.
  A Mars notice standing when only firmware waits is withdrawn without a new one, and the file
  keeps its time with a `wording<TAB>withdrawn` mark, so the firmware notice follows a week
  after the first.
- The notification is withdrawn (`store.update_done`) and forgotten once neither packages nor
  firmware wait: packages are done when the system was upgraded since the notification or none
  waits, and firmware when a read said none waits (a failed read keeps it). A check whose lists
  failed to download still withdraws on the upgrade alone.

## Catalog data and live data

- The catalog (`~/.cache/mars/store/catalog-v1.mcat`) is built daily by a CI job from AppStream,
  the Arch package lists and the AUR. It says what an app *is*: names, text, pictures,
  categories, popularity. It is never the source for what is installed or which version is
  current: it lags the mirrors by up to a day.
- Live data (`Live`) is read from this machine: pacman's local and sync databases, the
  part-of-mars list and the running kernel's package. Every row's `state`, `version` and `to`,
  the app page's `installed`, `removable` and `part_of_mars`, the Installed page and the repo
  half of search's "Other packages" come from it.
- What any part of Mars reads of pacman the same way comes from `mars-pacman`: `vercmp`,
  `Relation` (`NAME[OP VERSION]`), `configured_repos`, the sync folder and db paths, and the
  sync db's archive (plain, gzip, zstd or xz, walked desc by desc with `for_each_desc`).
  A repo whose db is missing is left out quietly; one whose db does not read (damaged, empty, or
  compressed some other way) is left out with a warning, so one bad repo never hides the others.
  `pacman/sync_db.rs` keeps only what the Store takes from each desc and how it holds it.
- Pages publish only once both are there, so a button never shows Install and then flips to
  Open a moment later.
- Open launches a `.desktop` the installed package itself put in `usr/share/applications`
  (pacman's `local/NAME-VERSION/files`), one that is a shown Application: the catalog's desktop id
  when it is among them, else the first. The catalog's id is a guess made before install (a
  Flathub id, or the AUR repo's own file), and many `-bin` packages take theirs from the vendor's
  archive instead. A package that installed none (a command-line tool) has no Open button. The
  list is read on first ask and kept until the live data is read again.
- `online` (serve.rs) is core's word on the network (`network`) and nothing else: one server that
  doesn't answer never disables Install for apps that come from others. A catalog download the
  server didn't answer is `catalog.unreached`, tried again after 15 s, 1 min, then every 5 min
  (`WebRetry`). An AUR lookup that failed under an open page is asked again on the same waits,
  which also covers one still in flight when the network came back. The network coming back starts those waits over, refreshes a stale catalog if
  one is wanted, asks the AUR again for the open pages whose lookup failed, and publishes them.
- The catalog is refreshed (downloaded when stale) only after core's `catalog` call, which core
  sends while the Store window runs. A backend core keeps for Settings > Drivers alone (no
  window) plans and runs jobs from live data and never downloads the catalog.

## Extensions

- An extension is a package named `mars-ext-ID`: the rule is `mars_ext::util`'s, shared with
  core's ext module (ADR 0004). A curated `extensions.toml` entry makes one a catalog app, and
  then install, remove, its page and search treat it as any app.
- `store.extensions` and Installed also take extension packages from pacman's lists, so one
  Mars ships before the catalog has an entry for it (the catalog lags a day) still shows, as a
  `pkg:` row. Installed lists it even when it is a dependency and not foreign, which the rule for
  other packages would skip.
- It stays out of Today and the categories because its curated entry has no categories and no
  screenshots (a bare app): nothing here filters it out.
- A repo package's subtitle names the repo pacman would take it from (`available`, repos in
  pacman.conf's order): "Mars" for `[mars]`, else "Arch Linux".

## Watching pacman

- Each repo's list is the newer of pacman's own (`/var/lib/pacman/sync`) and the Store's copy
  (`plan/CONTEXT.md`), by the server's date both keep. Pacman's is only as new as the last
  `-Sy`, so without the copy a click on the update notification would open a page saying
  everything is up to date. One that doesn't read gives way to the other. `PrivateSync` rewrites `lists-changed` beside its lists once a
  refresh brought anything new, and an open Store reads again then.
- The live data is read again when `/var/lib/pacman/db.lck` is deleted, not on changes inside
  `local/`. pacman holds that lock for the whole transaction (and for `-Sy`), and removes it
  only after the local and sync databases are fully written. Watching `local/` would fire once
  per package folder, mid-transaction, while the database is half written.
- `MARS_STORE_PACMAN_DB` replaces `/var/lib/pacman` (pacman's `--dbpath`); the tests point it
  at an empty folder so a test's rows don't depend on what the machine has installed.

## Held packages

- A package pacman is told to ignore (`IgnorePkg`, `IgnoreGroup`, patterns included) is skipped
  the same way: Update all leaves it out, so counting it would keep the page from ever reaching
  "up to date". Its `undone` is null, and it has no Install Anyway: the user's own setting says
  no, and only they lift it. mars-undo writes its holds as `IgnorePkg` too, so a package in the
  held file goes by the held rule alone and an ended hold doesn't linger as an ignored package.
- After an undo, mars-undo lists the packages the undone update brought in
  `/var/lib/mars-boot/held` (`NAME<TAB>VERSION`, readable by everyone; `MARS_STORE_HELD` replaces
  it in tests). A package whose newest repo version is at or below its held version is not an
  update: `updates()` and `state()` leave it out, so the counts, the notification and Update all never
  include it. Installed shows it as skipped (the word people read; the code's is held): a held
  app is a row after the app updates carrying `held {undone, offered, installed}`, a held system
  package a line after the system updates (`held: true`), `held {apps, system}` counts both, and
  the summary names them after the updates ("· Firefox 146.0 is skipped", or "Firefox 146.0 is
  skipped. Everything else is up to date." with none). Every version about a hold is shown
  without epoch or pkgrel (`pacman::shown_version`), as people read it. Only packages a repo still offers are shown: the summary must agree
  with what Update all leaves out. The rule is the same `vercmp` one mars-undo applies, so
  the Store agrees with what pacman skips (IgnorePkg in `/etc/pacman.d/mars-undo-held.conf`)
  even before mars-undo has dropped an ended hold. Planning needs nothing of its own: pacman's
  `-Sup` skips the ignored names.
- Install Anyway (`store.plan {kind: install_anyway}`) installs the offered version, which may
  be below the undone one, so the row's menu and the question name `offered`. pacman resolves
  dependencies with ignored packages left out, without asking, so a held app that needs another
  held package (firefox needing a held icu) can't be planned as `-Sup -- firefox`: the planner
  first resolves `-Sp --needed -- PKG` with the holds lifted (a copy of `/etc/pacman.conf`
  without the `Include` of the held file, in the plan cache), names every held package in that
  list as a target too, then plans `-Sup --needed -- PKG HELD...` with the holds in place.
  pacman takes a named package even while IgnorePkg lists it (its question's default is yes, and
  `--noconfirm` takes it), so the plan shows what the job will do. The plan carries
  `ends_holds: true` and `held {version, also}` for the question; its job runs `store-helper
  update --anyway PKG HELD...`, which has mars-undo's `held-drop` end those holds once the
  upgrade has succeeded (job/CONTEXT.md).

## Part of Mars

- The list is read by `mars_pacman::OwnPackages`. On a machine installed from packages it is what the installed `mars`
  package names: `%DEPENDS%` is needed, `%OPTDEPENDS%` may go. Without that package (a checkout), or when its entry can't be read, it is
  `$XDG_STATE_HOME/mars/store/part-of-mars`, which `setup.sh` writes from `packages.txt` (`NAME` or `NAME optional` per line).
  A machine with both follows the package.
- Always needed, whatever the list says: `store-helper`'s `KEPT` (a test compares the two, so the page never offers what the helper
  refuses after the password) and `mars-hw-*`, which the next update would install again.
- An app's page says "Part of Mars" of what must stay, and offers Remove for the rest, Mars's optional apps too.
- A graphics maker's packages (`gpu-*:` lines) are optional in the `mars` package, and needed in a checkout's file.
- `/var/lib/mars-store/removed` is written by the root helper with every package the Store
  removes (`MARS_STORE_REMOVED` names another in tests); `setup.sh` and `apply.sh` skip those. A removed app is no longer shown as
  part of Mars.
- Removable = installed and (not listed, or listed `optional`).
- Restart needed (`restart_rule.rs`) is the contract's proposed list; the running kernel's
  package is read from `/usr/lib/modules/$(uname -r)/pkgbase`.

## AUR updates on Installed (`installed/aur_watch.rs`)

- `AurWatch` is the one owner of what waits in the AUR (`src/aur/CONTEXT.md`), for Installed's rows
  and for Update all's plan. It starts with `watch_aur`, core's own call sent beside
  `watch_firmware` only while the window runs, or with the first Update all plan; until then no
  thread and no request exist.
- The RPC's answer is shown at once and the marks land after the comparison, on one thread. It
  looks again when the network is back, after a job, and, only once `watch_aur` came, 30 minutes
  after the last look: the serve loop's own deadline, never a poll. An AUR that can't be reached
  keeps what the last look found.
- An Update all uses the last look unless it is older than that, failed, or a package was
  installed, updated or removed since (told by a hash of names and versions: keeping the old
  databases to compare would hold them in memory twice). A repo list refreshed by the plan itself
  is no reason to look again.
- One row for each base, as in Update all's sheet, so the two counts match.

## Firmware updates (`firmware/`)

- fwupd (2.1.10) is asked on the system bus (`org.freedesktop.fwupd`, `/`), from the first
  `watch_firmware` call until core's input ends. Core sends it beside `catalog` only while the
  window runs, and no client can relay it (core's store module relays a fixed list of ops), so
  Settings > Drivers, Welcome or Open With never start fwupd. Each read is one connection of its own, dropped once
  read: a client fwupd has registered (`SetFeatureFlags`) keeps it running, and Mars's fwupd
  quits 30 s after its last client. Changes are heard on a second connection that only holds a
  match rule (signals sent by the service, never a method call), which doesn't start fwupd:
  `Changed`, `DeviceAdded`, `DeviceRemoved` and `DeviceChanged` read again once they have been
  quiet for 500 ms, and never later than 2 s after the first of a burst. A read changes nothing
  in fwupd, so it can't set off another. When the signals end (the bus restarted) the watch says
  so and ends; it starts again at the next `watch_firmware` (a backend started for the window) or
  when a firmware job ends. Both connections are zbus's own
  `Connection::system()` (it reads `DBUS_SYSTEM_BUS_ADDRESS`; an empty one is an error).
- `SetFeatureFlags(show-problems)` comes first. Bits from fwupd's
  `libfwupd/fwupd-enums.rs` (`FwupdFeatureFlags`): show-problems `1 << 7`, requests `1 << 4`.
  Without show-problems fwupd answers `GetUpgrades` for a device it holds back (AC power, battery,
  lid) with "is not updatable", so the row would vanish instead of saying why. Requests is never
  claimed: nothing listens for `DeviceRequest`, and with it set fwupd would wait in
  `waiting-for-user` for an answer nobody sends; without it fwupd refuses such a device with
  `NeedsUserAction` (`fu-engine.c`, ~3461). The read never needed it (only the install looks).
- Normal answers, not failures: fwupd not installed or not startable (`ServiceUnknown`,
  `NameHasNoOwner`, `Spawn.*`: summary `state: unavailable`, no rows), no devices, and
  `GetUpgrades` / `GetHistory` failing `NothingToDo` ("No releases found", "current version is
  ..."), `NotSupported` or `NotFound`. Another failure of one device's `GetUpgrades` leaves only
  that device out. A read that fails or takes over 2 minutes is dropped: the last rows stay, or,
  before the watch has shown anything, `state: unavailable`. A failed read is tried again after a
  minute (or at fwupd's next change): fwupd sends no signal while it sits idle, so waiting for one
  would leave the page unavailable until the window closed.
- The summary goes to core as a merge (`{"topic": "store.installed", "set": {"firmware": ...}}`,
  applied with the hub's merge patch) because the full `store.installed` is built from the
  catalog, which a first run offline doesn't have; full snapshots carry the same value
  (`reading` until the first read lands).
- Device flag bits (`FwupdDeviceFlags`): updatable `1 << 1`, supported `1 << 5`, needs-reboot
  `1 << 8` (`restart: to_finish`), needs-shutdown `1 << 17` (`shutdown`), updatable-hidden
  `1 << 37`. Some plugins set needs-reboot only once the write is done (the `test` plugin's
  `NeedsReboot`, then UpdateState 4 and the old version until the restart), so a job that
  installed reads its device again and keeps the stronger of the two restarts. `Problems` is
  `FwupdDeviceProblem`. `Urgency` is 1 low .. 4 critical; urgent is
  high, critical, or any `Issues` (CVE ids).
- `flags.rs` is the one table of plain lines for what holds an update back (charger, battery,
  lid, ...). The install job's own power checks reuse its lines (`HeldBack`).
- Only devices fwupd calls updatable (or updatable-hidden) are asked for upgrades, and only the
  first release counts: fwupd sorts them newest first. An updatable-hidden device is shown only
  when one of its `Problems` has a line, as `unavailable` with no action; one held back for a
  reason no person can fix (`UpdateError` "No vendor ID set" on the KEK/db certificates) is left
  out, as is a lower-priority device (another device covers the same hardware).
- Left out in this first version: an update whose offered release asks the person to do
  something (`UpdateMessage` / `UpdateImage` on the release: replug, press a button). The
  device's own `UpdateMessage` is never read: listing releases copies the release's message onto
  the device as a side effect (`fu-engine.c`, ~5927), so it flips between reads. `RequestFlags`
  can't tell either: the uefi_capsule plugin gives every capsule device allow-generic-message
  (`fu-uefi-capsule-plugin.c`), system firmware included, for the requests it may send while
  installing. Devices needing such a step are hidden in this version by decision; one that asks
  anyway while installing ends the job with a plain line (below).
- Secure Boot: KEK (`uefi_kek`) and PK (`uefi_pk`) updates are left out when Mars's own keys are
  in: they must be signed by the platform key, which is then Mars's. db updates (`uefi_db`) stay
  shown: they are signed by Microsoft's KEK, which Mars enrolls too (`root/etc/mars/secureboot`,
  `enroll-keys --microsoft`). The revocation list (`uefi_dbx`) is always shown. The mark is the
  root helper's documented anyone-may-ask `status` over `/run/mars/secureboot.sock`
  (`enrolled` other than `no`); `machine.rs` is a second reader of it beside core's
  `util/root_socket.rs` (tied to core's `CmdError` and mailbox, so not shared from here) and must
  follow that helper's answer format. It waits 20 s like core's `READ_WITHIN` (the socket's
  `PollLimitIntervalSec` plus 10 s). No answer, or one without `enrolled`, means not Mars's: the
  row shows and fwupd refuses at install if the update can't apply. Asked only when a KEK or PK
  update is there.
- Kinds and names (`device.rs`, `naming.rs`): the system firmware is the `uefi_capsule` device
  whose `Icon` holds `computer`: fwupd adds that icon only to the ESRT system-firmware kind,
  together with the host-firmware private flag that isn't on the bus
  (`fu-uefi-capsule-device.c`); its name may be anything a quirk set. The embedded controller has
  no such sign and is still told by "embedded controller" in its name. "System firmware",
  "Embedded controller", "Secure Boot revocation list", "Secure Boot key (MAKER NAME)" for KEK, PK
  and db, "SSD (MAKER MODEL)" for NVMe, "Drive (...)" for ATA and SCSI (whether those spin can't
  be told), else fwupd's name without trademark signs. fwupd's `uefi_pk` says its vendor is
  "Unknown", which is left out.
- `notes` (`description.rs`) has the shape storebuild's AppStream `<description>` gets
  (`storebuild/src/appstream.rs`): one entry per paragraph, a list as one entry of `• ` items
  joined by a newline, whitespace collapsed; text that can't be unescaped (an HTML entity) is kept
  as written. storebuild's renderer is part of its component walk, so the two aren't shared.
- `checked` is the later of the `lvfs` remote's `ModificationTime` (when enabled; `u64::MAX`:
  never downloaded, and then `checked` is null whatever else) and the last successful
  `fwupd-refresh.service` run. `ModificationTime` is the metadata file's mtime, which stays put
  when fwupd-refresh finds the signature unchanged, so alone it can be days old. The run is read
  from systemd over the system bus (any user may): `Result` == `success`, `ExecMainStatus` 0 and
  `ExecMainExitTimestamp` (µs; 0 never). The unit takes exit 2 as success too
  (`SuccessExitStatus=2`), and fwupdmgr exits 2 when it skipped the server because the list was
  younger than its refresh interval: such a run checked nothing on `org.freedesktop.systemd1.Service` at the unit's own
  path (`/org/freedesktop/systemd1/unit/fwupd_2drefresh_2eservice`), which systemd loads on
  demand where `GetUnit` would fail for an unloaded unit. Any failure adds nothing, and it isn't
  asked when there is no list.
- `maker_note` shows once there is a list and no system firmware device carries the supported
  flag (fwupd sets it when LVFS's list names one of its GUIDs): no device at all means the
  firmware offers no capsule updates (no ESRT), which comes to the same.
- `last_result` is `GetHistory`'s newest entry by `Modified` whose `UpdateState` ended (2
  success, 3 failed, 5 failed-transient) and whose device flags hold needs-reboot or
  needs-shutdown: only an update that finished while the computer started is news afterwards; a
  live update was seen ending on the page.
- Skipped: a release that failed twice on a device is skipped until a newer one is out.
  `$XDG_STATE_HOME/mars/store/firmware-failures` holds `DEVICE_ID<TAB>VERSION<TAB>COUNT`, written
  beside and renamed over; recording a failure for one version forgets the device's others. The
  install job records the failures (`FailuresFile::record_failure`), and an install that worked
  (Install Anyway included) forgets all of its device's (`record_success`), so the same version
  offered again later, as after the device went back to older firmware, isn't Skipped.
- The live session (the ISO, told by `/usr/lib/mars-live`, which only the live layer has) shows
  no rows, `state: unavailable`, and never asks fwupd. Nothing in Mars told the live session
  apart before this.
- Firmware waiting: `$XDG_STATE_HOME/mars/store/firmware-waiting` holds `{"count": n}` (the
  summary's `count`), written beside (`.part-PID`: the window's backend and `check` both write
  it) and renamed over after every read that landed: each
  of the watch's (so an update installed from the window clears it at once) and `check`'s. fwupd
  not installed is a read that landed (0); a failed read, and the live session, leave the file as
  it was. The same value is not written again, so core's watch on it doesn't fire for nothing.
  Core mirrors only `count` (`store.firmware_waiting`, Settings > Drivers); mars-store is the
  only writer and the only one that counts.

## Firmware install job (`firmware/install/`)

- `store.run {kind: firmware, device, version, anyway}` carries ids only. The release comes from
  the watch's last read (`Firmware::offered`, which keeps fwupd's addresses, checksum and file
  name; the published row doesn't), and a version other than the offered one is `stale`: the
  request can't point the job at another file. The real wall is polkit
  (`50-mars-firmware.rules`: an admin's password for every install, every time), so nothing in
  the request has to be trusted for safety; checking it here only keeps the job honest. A
  skipped release without `anyway` is refused with its own code, `skipped`.
- No pkexec and no store-helper: fwupd is the root side, and asks polkit by bus name itself. The
  `Install` call carries D-Bus's allow-interactive-authorization flag so Mars's agent shows the
  prompt (fwupd 2.1.10 asks with user interaction allowed either way, `fu-dbus-daemon.c`).
  Its options are empty: fwupd 2.1.10 reads only `install-flags` (reinstall, older, branch
  switch, no-history, emulated) and the older booleans for the same flags, none of which an
  update needs. `SetFeatureFlags` goes first on that connection with the read's flags, so fwupd
  treats the installing client as it treated the reading one (no requests, see above).
- One system bus connection per job, opened after the Mars lock and dropped at its end, carries
  `SetFeatureFlags`, `GetReportMetadata` (`BatteryThreshold`, the system's own minimum; a
  device's `BatteryThreshold` is that device's battery, which fwupd already reports as a
  problem), the second `GetUpgrades`, then the `PropertiesChanged` match rule and `Install`.
  It has no method timeout. Each call before `Install` is bounded by the read's 2 minutes and
  raced against Cancel. `Install` has no client-side bound at all: fwupd and polkit time out on
  their own, and a client giving up mid-write would say "didn't finish" while fwupd still writes.
- The Mars lock (`/run/mars-store/lock`, job/CONTEXT.md) is taken first, as package jobs take
  it, so a firmware job and a package job never run together, in this process or another; the
  serve loop's one-job rule keeps it to one firmware job at a time. The job shows
  `plan` ("Getting ready") while it asks fwupd and checks, and `waiting_lock` only while another
  job holds the lock. Unlike a package
  job it never waits for `db.lck`: pacman running refuses the job, as do an armed undo
  (`undoing` set in `/var/lib/mars-boot/history.json`, the file Update History reads), a list
  over 30 days old (`checked`), no charger or a battery under 30% (or fwupd's minimum when
  higher) on a computer with a battery, and a shut lid. Checked after the lock, and again after
  the download, just before `Install`, together with a second `GetUpgrades` for the device: a
  release whose version or SHA-256 is no longer the one downloaded is `stale`, and nothing goes
  to `Install`.
- Secure Boot is fwupd's to check, not Mars's: only a capsule staged for the ESP needs fwupd's
  signed loader, its path depends on the architecture, and a capsule-on-disk device needs none.
  fwupd refuses with `NotFound` naming `….efi.signed` (`fu-uefi-common.c`, ~118), which reads
  "The firmware updater isn't signed for Secure Boot yet." and isn't counted.
- Download: each https address of the release in turn, through mars-fetch, at most its `Size`
  plus 1 MiB and never over 256 MiB (a release with no `Size`, or a `Size` over 256 MiB, is
  refused), within 2 minutes plus a second per 128 KiB of that limit (256 MiB: about 36
  minutes; mars-fetch also gives up after a minute with no bytes). The slack is for metadata
  whose size is a little off (fwupd's test releases say 10 bytes for a 42 KB file), which would
  otherwise fail the same release every time; the checksum proves the file. The limit follows
  `Size` because the file is held in memory until fwupd reads it.
  The file is a memfd (`MFD_ALLOW_SEALING | MFD_CLOEXEC`), never on disk: curl writes it
  through `/proc/<mars-store's pid>/fd/N` (not `/proc/self`: that would be curl's own, and the
  close-on-exec fd isn't passed to it), mars-fetch's removal of a failed download's path fails
  harmlessly there (a `/proc` fd link can't be unlinked), and the next address truncates it.
  Before the SHA-256 check it is sealed (write, shrink, grow, seal; first, as any process of
  the user can open it for writing through `/proc` just as curl did) and that fd goes to
  `Install`: fwupd streams a sealed fd as it is, but copies an unsealed one whole into its own
  memory first (`fu_dbus_daemon_invocation_get_input_stream`; `fu-unix-seekable-input-stream.c`
  wants all four seals).
  A file under `$XDG_RUNTIME_DIR` would also count against that tmpfs's quota, which on a small
  machine is under 256 MiB. Cancel drops the download (curl is killed) and the memfd with it.
- Phase: fwupd's `Status` after `waiting-for-auth` (or any `device-*` writing status) moves the
  job to `install`; a `Percentage` before the password prompt doesn't. A failure before
  `device-restart`, `device-write`, `device-erase` or `device-verify` was seen says "Nothing was
  changed on your device."; after, it asks to keep the computer plugged in and try again.
  `scheduling` (a capsule staged for the next start) doesn't count: it writes the ESP and EFI
  variables, not the device.
- fwupd can still refuse at `Install` after the download, each refusal a plain line that never
  counts toward Skipped: `NotFound` (the device isn't connected, or the signed loader above),
  `VersionSame`, `VersionNewer` and `NothingToDo` (`stale`; the rows are read again after every
  job anyway), `AcPowerRequired` and `BatteryLevelTooLow` (`power`), `AlreadyPending`, `Busy`
  and `NotReachable` (`blocked`), `BrokenSystem` (`firmware_failed`). `NeedsUserAction` is
  `blocked`, with `unchanged` false once past the password: without the requests feature flag
  fwupd says it from detach, after the plugin already put the device in update mode.
  `AuthFailed`, `PermissionDenied` and `AuthExpired` are `auth_refused` (`canceled`); fwupd
  also says `AuthFailed` when it can't reach polkit at all (`fu-polkit-authority.c`), so the
  line says the update wasn't allowed without blaming a typo. `Internal` "daemon was stopped"
  (fwupd stopped or restarted mid-install) is a cut-off.
- What counts toward Skipped follows fwupd's own line (`fu-engine.c`: a write failure marks the
  update failed unless it is power, user action or a broken system): before the password only
  the file itself (`InvalidFile`, `InvalidData`, `SignatureInvalid`, `Read`, `Write`; anything
  else then is fwupd's fd and argument checks); past it every error but the ones above. A call
  cut off without an answer (the bus gone) isn't counted: it says nothing about the release.
- `Install` has no time limit: giving up the wait would not stop a flash, and a job that said
  it ended while fwupd still writes would free the Mars lock for the next one. A hung fwupd
  holds the job (and the lock) until it answers or leaves the bus.
- A job thread that stops without reporting its end (a panic) ends by kind as it unwinds
  (`Progress::ended_unexpectedly`): before Cancel closed, "didn't install", unchanged; after, the
  "didn't finish" line with `unchanged` false, never "nothing changed".
- `Report::Ended` names what to read again (`After`): pacman's data, firmware, or nothing. After
  a firmware job the watch is restarted whether or not one ran. The last read stays shown until
  the new one lands, but a run is checked only against rows the current watch read, so one asked
  in between is refused `not_found` as if nothing had been read: those rows can't know the
  version just installed or a Skipped the job just recorded. A re-read that fails keeps
  refusing runs until a later one lands. Each
  watch is numbered; news from an older one (a read or its end landing after it was replaced)
  is ignored.
