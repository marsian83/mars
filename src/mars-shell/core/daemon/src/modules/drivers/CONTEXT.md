# drivers: Settings > Drivers

Core reads what drives each device and what else could; installs and removes go through the
Store (its planner, lock, job and helper). The root side (a pacman hook, a modprobe mask, a
boot unit) owns the trial and the way back; this file is the contract between them.

## Topic `drivers` (state, only while followed)

```
{ready: b, online: b, laptop: b, devices: [device],
 fixes: [{id, part: s, summary: s}] (about::hardware_fixes: what mars-hw set up here)}
device = {id: "pci:0000:01:00.0"|"usb:1c7a:05a5"|"acpi:OVTI08F4"|"cpu",
          kind: "graphics"|"network"|"sound"|"fingerprint"|"bluetooth"|"camera"|"processor",
          heading: s (the kind in words), name: s,
          about: s ("Graphics, runs the desktop"; ", firmware missing"; a processor's ", newer
          fixes load at the next restart"),
          module: s|null (what drives it: a kernel module, a libfprint fork's or the microcode
          package; null is no driver), card: card|null, choices: [choice]}
card   = {text: s, note: s|null, actions: [{do: "change"|"keep"|"again"|"restart"
          |"add_fingerprint"|"store", label: s, primary: b, choice: s|null (of a change)}]}
choice = {id: "builtin"|"nvidia"|"rest"|"wl"|"microcode"|ENTRY_ID, label: s,
          in_use: b, installed: b, recommended: b,
          restart: "none"|"to_use"|"to_finish",
          action: "use"|"install"|"remove"|null, unavailable: s|null}
```

`drivers.trial` carries:

```
trial = {device: "pci:…", to: s (module), from: s (module), boots: n, started: n (unix s),
         stage: "to_restart"|"running"|"not_running"}
off   = {why: "unkept"|"session_failed"|"no_module"|"by_hand", kernel: s|null, at: n}
```

- `stage`: `to_restart` while `boots` is 0, whatever drives the card: the trial is the restart, and
  until then the old driver still being bound says nothing about the new one. After it,
  `running` when `to` is bound to the device, else `not_running`.
- A device has a `card` when it needs something or has a choice; core decides its words and its
  buttons, so the page only draws them. Everything else is a plain row. NVIDIA's card is one of
  the `Standing`s in nvidia_card.rs, read in this order: from elsewhere (none of Mars's three
  packages installed, and either another one provides `NVIDIA-MODULE`, as the AUR's
  `nvidia-580xx-dkms` does, or an installed kernel's `modules.dep` lists the module:
  NVIDIA's own installer, or `nvidia-340xx-dkms`, which doesn't say it provides it), and then
  off, in use or not in use, never with a choice, since Mars's packages conflict with such a
  driver. The hook watches over the providers among them, so `off` can be about a driver from
  elsewhere for any `why`. Then too old, not installed (removed and still loaded,
  signed drivers only, offered), its trial's `stage`, `off` and why, running, waiting for a
  restart, not running. While a trial didn't start or the driver isn't running, nvidia-utils
  still blacklists nouveau, so the card may have no driver at all: the words follow what is
  bound. Off for want of a module, choice `rest` installs what the other kernels lack (their
  prebuilt package, or their headers for DKMS); from a prebuilt package to DKMS takes Remove and
  Install, since the two conflict. Broadcom's is `wl_card` (module_drivers.rs), a catalog driver's is in
  catalog_devices.rs, the processor's (microcode missing) in devices.rs.
- `runs the desktop` (graphics.rs) is the one card of a hybrid whose built-in panel (an eDP, LVDS
  or DSI connector) is connected; with none or several, nothing is said.
- A hybrid with a battery also says whether NVIDIA's card sleeps (`power/runtime_status`, whose
  read never wakes a device). sysfs sends no change for it, so it alone is read again every 5 s,
  only while the page is followed and NVIDIA's driver drives the card.
- Bluetooth (USB interface e0/01/01, PCI class 0x0d11) and cameras (USB interface 0e/01, an IPU of
  PCI class 0x0480) are listed only (listed_only.rs), unless a catalog entry already has them. A
  USB name is the device's own `product` or `usb.ids`' (Bluetooth the other way round: its own is
  often "Wireless_Device").
- `online` false: every `action` is still listed; the page disables it with "Connect to the
  internet to change drivers" (a remove works offline, so only installs are disabled).
- Devices are in the kinds' order above. A device has choices only when there is something to
  choose.
- `action`: `install` on a choice whose packages are missing; `remove` on an installed choice
  other than builtin; `use` on builtin while another choice is installed (the same plan as that
  choice's remove); null otherwise. An installed choice that isn't loaded yet needs a restart,
  not a button (`restart: to_use`).
- Nothing is read while no one follows. The uevent socket and the inotifies on the fetched
  catalog's folder and on pacman's lock are always open (driver offers, below, share them);
  networkd is watched only while followed. While followed, core reads again when
  pacman's `db.lck` is deleted, when `trial` or `off` change, when the fetched catalog file
  changes, after device changes have settled (any `usb`, `pci` or `acpi` uevent, since a PCI
  function with no driver to bind sends only `add`, and `bind`/`unbind` of any subsystem,
  since PCI and I2C drivers bind there: read
  500 ms after the last one, and at most 3 s after the first, so a flapping device can't
  postpone the read forever), and when networkd's `OnlineState` changes (`offline` is offline;
  networkd unreachable counts as online, so the buttons never lock for want of a signal).
- What is kept between reads (the libfprint list, the configured repos, the sync dbs' versions)
  stays across page opens: each is stamped with its files' times, so a stale copy can't be
  used, and opening the page doesn't decompress every sync db again.

## Catalog (out-of-tree drivers as data)

The driver catalog, read with `mars-driver-catalog` (its format, checks and copies:
`drivercat/CONTEXT.md`) from the copy the Store fetches (`$XDG_STATE_HOME/mars/store/
drivers-v1.toml`, none when no state folder can be named) and the one Mars ships
(`$MARS_PREFIX/share/mars/store/drivers.toml`): the higher `serial` that parses wins
(`newest_valid`); entries the lenient reader skips are logged. Read on every page read. Tests
place both under `Places::under` with `fetched_file_in`/`shipped_file_in`.
- Only `fingerprint` and `camera` entries are shown; entries of the other kinds are skipped.
- Hardware: USB devices from `/sys/bus/usb/devices/*` (`idVendor`/`idProduct`; interfaces have
  neither), PCI functions (`vendor`/`device`, every class), ACPI devices with a `hid` whose
  `status` has bit 0 (present) set or no `status` (`/sys/bus/acpi/devices/*`), each as the
  catalog's `Device` (ids are parsed by the crate only). Only read while the catalog has
  entries, and only devices an entry names are kept. A PCI function already listed in its
  class group (graphics, network, sound) takes no catalog offer: one row per `pci:ADDR`. A
  device's drivers: every bound interface's for USB, its own `driver` link for PCI, for ACPI
  its own else `physical_node/driver`. A device is in one entry at most (the crate's check).
- Packages: an entry not installed is offered only when every package it would install is in a
  configured repository's sync db (`pacman-conf --repo-list`, `sync/REPO.db`, first repo
  wins; read with `mars-pacman`, only for the matched entries' `packages` and `replaces`,
  kept while the db files' times and the wanted names stay the same). The repo list is kept
  while pacman.conf and the files it includes keep their times (`mars_pacman::config_files`),
  so `pacman-conf` runs only when they change; a failed run isn't kept. Never the AUR.
- Stock covers a device not installed: `libfprint` = its USB id is under "# Supported by" in
  the installed libfprint's own list, `/usr/lib/udev/hwdb.d/60-autosuspend-libfprint-2.hwdb`
  (`util::fingerprint_readers`); `module` = the entry's stock `module` is bound (USB: to one of
  the device's interfaces; `-` and `_` the same), any other module doesn't count. Covered and
  not installed: not listed.
- Not installed, and the repo's stock package has reached `stock_from` while the local one
  hasn't: nothing is offered, since a system update brings the support. The device is listed
  with no choices and a card that opens the Store. Once the local one
  has reached it too, the device is not listed.
- Installed (every package): the list then is the fork's, so it can't judge stock. **Retired**
  only when the entry has `stock_from` and the repo's version of `Driver::stock_package` is
  `vercmp` >= it: builtin recommended, and the card offers the switch; the entry is not recommended. Without `stock_from`: **in use**
  (`remove`, builtin `use`) forever.
- Builtin is `installed` when every one of `replaces` is (always, with none): an installed entry
  conflicts with them, so a retired entry's builtin is recommended and not installed.
- `in_use`, as for nvidia and wl: module entries, builtin while the stock `module` is bound and
  the entry while its `offered_module` is; libfprint entries, the entry while installed
  (fprintd loads the library) and builtin never (a reader stock covers isn't listed).
- Partly installed is not installed: `install` asks for the missing packages only.
- `module`: a libfprint entry's first package while installed, else the module bound to the
  device. Builtin is "Standard driver" (fingerprint) or "Built-in driver" (camera).
- `restart`: libfprint entries `none` (fprintd's hook, below). Module entries
  `Restart::of_module` as nvidia/wl, loaded meaning `offered_module` is bound: installed after
  boot and not bound → `to_use`; not installed and still bound → `to_finish`.
- Remove (and builtin `use`) installs `replaces` (`store.plan {install}`): the entry's packages
  conflict with them, so pacman takes them out in the same transaction, which a plain remove
  can't do while fprintd depends on `libfprint`. An entry with nothing to put back is a plain
  remove. The Store's plan lists what an install takes out in `replaces` (its own reading of
  pacman's conflicts, both for the driver and for the way back) and its job removes only those.
  fprintd loading the new libfprint is the root side's: the pacman hook `mars-fprintd.hook`
  runs `systemctl try-restart fprintd.service` after any change to `usr/lib/libfprint-2.so*`.

## Driver offers (notifications, always)

A device whose choice on the page is `install` and recommended gets one notification, ever: a
catalog device (not retired, not installed, not a "system update adds support" note, not covered
by stock), an NVIDIA card from Turing on, or a Broadcom card only `wl` drives
(`module_drivers::may_have_a_driver`). The processor's microcode never does ("a driver" would be
the wrong word), nor does a device with one of its drivers installed: that one is recorded as
offered without a note, so going back from it doesn't bring the offer of what was just removed.
"A driver is available for your NAME" (the page's name for it), "Settings > Drivers can install it.",
key `mars-drivers-offer-DEVICE_ID`, body click or Open → `drivers.note_answered` → Settings >
Drivers. Once posted (notify answered the `notify.post` without an error) the device id goes
into `$XDG_STATE_HOME/mars/drivers-offered`, one id per line, and is never offered again,
whatever became of the note; an observing core posts nothing and records nothing. A post
notify refused (restarting, queue full) or never answered is not recorded, and its device
counts as unseen, so the next look reads everything again; the posts that did go through are
recorded all the same. A record that exists but can't be read (anything but missing) means
no posts and no write, logged once until a look reads it again. The record file and the post
are `util::offered_record`, which ext's offer of a device's extension uses too.
- Looked at once when core starts, when the fetched catalog changes, when pacman's `db.lck`
  is deleted (every transaction ends so, a sync db refresh included: a driver installed, or its
  package newly in a repo), and when device changes settle (the page's uevents and settling). Each look reads only the catalog and the devices'
  ids first; the page's full read (`Facts::read`, with the page's `Kept`, which it hands back)
  runs only when a matched, never-offered device is there that the last look didn't see, or on
  start, catalog and pacman changes. The attached ids skip PCI functions listed in a class
  group, as the page does (`attached::catalog_matches`). Nothing stays in memory between looks
  but those ids.

## Topic `drivers.trial` (state, always)

`{trial: trial|null, off: off|null}`: the same two values, from an inotify on
`/var/lib/mars-drivers`, so the notice needs no page. Once the
trial's restart has happened (`stage` isn't `to_restart`), core posts a
critical notice once per trial per core run (key `mars-drivers-trial`, so it stays until
answered) and withdraws it when `trial` goes: "Trying NVIDIA's driver. Keep it?" with Keep and Go back,
or, when `not_running`, "NVIDIA's driver didn't start" with Go back only. Answers come back as
`drivers.note_answered {id, key}`: Keep runs `drivers.keep`, Go back (and a driver offer's
`default` or `open`) opens Settings > Drivers.

When `off` is `unkept` or `session_failed`, core also says "Back on the built-in driver" (key
`mars-drivers-back`, click opens Settings > Drivers), critical so it outlasts the lock screen at login, and withdraws it
when `off` goes. It is said
once per `at`, kept in `$XDG_STATE_HOME/mars/drivers-went-back`, so later logins stay quiet; an
observing core says nothing.

## Commands

- `drivers.plan {device, choice}` → `{plan}`: works out the packages (below) and asks the Store
  `store.plan {kind: "packages", title, install: [names]}` or `{…, remove: [names]}` (never both:
  the Store refuses that). The
  answer is the Store's plan, run with `store.run {plan}` and followed on `store.job`. Follow
  `store.job` before asking: following it is what keeps a Store backend without the window.
  Errors: `not_found` (no such device or choice), `refused` (the choice can't be used: its
  `unavailable`), the Store's codes.
- `drivers.keep {}` *acts* → `{}`: `systemctl start --no-ask-password mars-drivers-keep.service`;
  `refused` unless the trial is `running` (Keep would keep a driver nobody has tried, or one that
  didn't start).
- `drivers.again {}` *acts* → `{}`: starts `mars-drivers-again.service`, which turns the mask off
  and starts a new trial (`boots=0`) from the next start; the page restarts after it. Someone who
  isn't an admin is asked for an admin's password. `not_found`
  while nothing is off, `refused` while `why` is `no_module` (the hook turns it on itself).
- `drivers.report {}` → `{text}`: the parts and what drives them, the trial, the installed driver
  packages, and this start's kernel warnings of those drivers (the start before's too once a trial
  went back). A kernel line is kept only when a listed module wrote it (its first word, or a
  bracketed `[nvidia_drm]`), so device names in input or USB lines never get in; lines with a
  serial number are dropped, and the rest and the parts' names go through About's redaction
  (`about::report::private_words`, core/redaction). At most 40 lines a start.
- Go back is `drivers.plan {device, choice: "builtin"}`: the remove of NVIDIA's installed
  packages (not the trial's list, which Try again writes without the video-decode one),
  which reads only pacman's local db, so it works offline.

## Trial state (written by root, read by core)

Folder `/var/lib/mars-drivers/` (0755, root). Files are `KEY=VALUE` lines, one key per line,
no quoting, unknown keys ignored, written atomically (temporary + rename in the same folder).

`trial` (0644), present only while a graphics driver change waits for Keep:
```
device=0000:01:00.0
to=nvidia
from=nouveau
packages=nvidia-open-dkms linux-zen-headers libva-nvidia-driver
started=1765000000
boots=0
```
- The pacman hook writes it after a transaction that installs an `NVIDIA-MODULE` provider when
  every installed kernel has the module (`modinfo -k KVER nvidia`); `device` is the PCI address
  of the first display-class (0x0300/0x0302) function of vendor 10de, `from` its bound driver
  then (empty when none), `boots=0`. No trial when that function is already bound to `nvidia`
  (one provider replacing another on a machine that kept the driver). A transaction that
  removes the last provider deletes `trial` and `off`. Only the drivers Mars installs have
  trials, so one from elsewhere (the AUR's 580) that replaces them deletes `trial`: counting on
  would turn off a driver nobody put on trial. One of Mars's own replacing another leaves it
  counting.
- An installed kernel, here and in core alike, is a `/usr/lib/modules/KVER` folder with a
  `vmlinuz` that a package owns (pacman's local db lists it), one per `pkgbase`; a folder left
  behind for the running kernel isn't one.
- `boots` counts boots that started with the trial in place: the boot unit (before
  `systemd-udevd`, `systemd-modules-load` and `systemd-udev-trigger`; udevd reads the modprobe
  files as it starts and rechecks them only every few seconds, so a later write is missed by the
  coldplug) adds one. It stays active once run
  (`RemainAfterExit=yes`): a second job can pull it in again later in the same boot (seen on a
  hybrid laptop, 1.3 s after the first run), and a oneshot that went inactive runs again: one
  boot counted as two and masked the driver on the trial's own boot. When the new value is 2 it
  applies the mask (`why=unkept`) and deletes `trial`, on that same boot. So the restart after the
  install is boot 1 (the trial), and one more restart without Keep goes back: the card says to
  hold the power button and start again if the screen stays dark.
- `mars-session@`'s OnFailure applies the mask and restarts (`why=session_failed`), only once
  the trial has booted (`boots` >= 1) and `device` is bound to `to`; otherwise it does nothing.
- `mars-drivers-keep.service` deletes `trial`, only once it has booted and `device` is bound to
  `to`; `mars-drivers-again.service` removes `off` and writes a new `trial`, only while a provider
  is installed with a module for every kernel (it only removes `off` when NVIDIA's driver still
  drives the card, or isn't one Mars installs). The active local session may start Keep without a
  password, an admin's also Try again (polkit rule). Nothing keeps by itself.

`off` (0644), present while the mask applies:
```
why=unkept
kernel=
at=1765000000
```
- `why`: `unkept` (boot counter), `session_failed` (OnFailure), `no_module` (the hook found an
  installed kernel without the module; `kernel` names it), `by_hand` (`mars-drivers off` on a
  TTY). The hook removes `off` once every kernel has the module again only when `why` is
  `no_module`; any other `off` stays until Go back removes the packages, Try again or
  `mars-drivers on` (neither of those two while a kernel lacks the module). Except `unkept` and `session_failed` once none of the drivers Mars installs is
  left: they are how that driver's trial went, so one from elsewhere in its place isn't held to
  them. `by_hand` stays.
- `trial=waits` beside `no_module`: nobody has kept this driver yet (its trial was ended by a
  kernel without the module, or it was installed without one). When the hook removes that `off` it
  writes a new `trial`, so a driver Mars installs never loads for the first time without the way
  back. A driver from elsewhere that has replaced it by then gets none.
- The modprobe files follow the state and live in `/run/modprobe.d` (mkinitcpio's `modconf`
  copies `/etc/modprobe.d` and `/usr/lib/modprobe.d` into the boot image, not `/run`; nothing
  in `/etc/modprobe.d` is ever written). Each change to the state writes them at once, and the
  boot unit writes them again from the state on every boot. `off` →
  `mars-drivers-off.conf` (blacklists `nvidia nvidia_drm nvidia_modeset nvidia_uvm` and
  `install M /bin/false` for each). `off`, or no NVIDIA module left for any kernel (Go back keeps
  `nvidia-utils` when something else needs it) → for every `nvidia*.conf` in `/usr/lib/modprobe.d`
  that blocks nouveau, a copy of the same name without those lines, which kmod reads in its place:
  modprobe.d has no way to undo a blacklist. Every NVIDIA driver package names its file so
  (`nvidia-utils.conf`, the AUR's `nvidia-580xx-utils.conf`), and the boot unit's condition looks
  for the same names; a package of another kind keeps its blacklist. A module with no
  `NVIDIA-MODULE` provider counts as one left, or nouveau would take the card from
  `nvidia-340xx-dkms`. `mars-drivers off` refuses such a driver: the hook clears an `off` without
  a provider, and NVIDIA's installer writes its nouveau blacklist to `/etc/modprobe.d` too, which
  kmod reads before `/run`.
  Root side: `/usr/lib/mars/root/drivers`.

## Decisions

- The way back is a modprobe mask written before udev and modules-load run, not a pacman undo
  at boot, a GRUB entry or an initramfs rebuild: it recovers on the same boot it is needed and
  touches no package.
- Installs and removes use the Store's existing verbs: no store-helper verb and no polkit action
  of the drivers' own. The one pacman hook starts the trial and keeps the mask in step.
- No `nvidia-suspend`/`-resume`/`-hibernate` services and no reconcile step at boot, following
  NVIDIA's advice for drivers 595 and later.
- Pre-Turing NVIDIA cards get the open driver only (owner's choice, open to revisit): the cut is
  the one constant `FIRST_WITH_OPEN_MODULE` in nvidia.rs.
- The page never starts the Store's catalog refresh; offline it only disables installs.

## Detection (all under `MARS_SYSROOT`, tests only)

- PCI functions from `/sys/bus/pci/devices/*`: `class`, `vendor`, `device` (read by
  `util::pci`, as About, Activity and Dictation read theirs), `modalias`, the `driver` link's
  name, a hybrid's connectors and `power/runtime_status` (above). None of these wakes a
  sleeping NVIDIA card; its config space and `power/control` are never touched. Kinds by class:
  0x0300/0x0302 graphics, 0x0280 network, 0x0401/0x0403 sound; ACPI devices only through the
  catalog (above). Names from hwdata's `pci.ids`, the bracketed name as About shows it, with its
  maker in front (makers.rs). A hybrid is a machine with more than one graphics function.
- NVIDIA cut: device id >= 0x1e00 (Turing on) on a display-class function gets the NVIDIA
  choice; older ones get none and a card that says so. Recommended on every
  Turing+ card (owner).
- Packages: when every installed kernel (above) is `linux` or
  `linux-lts`, `nvidia-open` / `nvidia-open-lts` for each; otherwise `nvidia-open-dkms` alone
  plus `PKGBASE-headers` for every kernel (the prebuilt and dkms packages both provide and
  conflict on `NVIDIA-MODULE`, so they never mix). Plus `libva-nvidia-driver`, and
  `lib32-nvidia-utils` when `lib32-vulkan-icd-loader` is installed. A headers package that
  isn't in the repositories (a custom kernel) fails the Store's plan, which says so.
- Every install is planned `system_first`: `nvidia-open` depends on a bare `linux`, so the
  Store's "behind the mirrors" check can't see that the kernel it needs is newer.
- Signed-only systems: `/sys/kernel/security/lockdown` with `[integrity]` or
  `[confidentiality]`, or `/sys/module/module/parameters/sig_enforce` = `Y` → the NVIDIA and
  wl choices are `unavailable`, and the card says so.
- Broadcom `wl`: the only hand table (`out_of_tree.rs`), because Arch packages carry no
  modalias data. Offered for a Broadcom 0x0280 function with no bound driver whose `modalias`
  no pattern of the running kernel's `modules.alias` matches (`*` and `?` only; read only for
  such a function), and for the chips only `wl` drives (14e4:4365 BCM43142, 43a0 BCM4360,
  43b1 BCM4352; b43 and brcmsmac don't, and brcmfmac has no PCI id for them) also while
  `bcma-pci-bridge` holds them, which binds them without bringing up the radio. Packages:
  `broadcom-wl` when every kernel is `linux`, else `broadcom-wl-dkms` + headers (they conflict).
- Firmware: `linux-firmware` and `sof-firmware` are part of Mars (packages.txt). A device whose
  driver logged "Direct firmware load for FILE failed" this boot (`journalctl --dmesg --boot
  --grep`, once per page open; the journal is readable by `wheel`) says ", firmware missing"; no package is offered. A driver
  that tries newer firmware names first (iwlwifi) logs each miss too, so a wireless card that
  registered its radio (`ieee80211` in its sysfs folder, which comes after the firmware) misses
  nothing.
- Microcode: `intel-ucode`/`amd-ucode` by `/proc/cpuinfo`'s vendor, as an install choice when
  missing.
- Installed packages and versions from pacman's local db (`MARS_STORE_PACMAN_DB` as the Store
  reads it, else `/var/lib/pacman`; its folders listed by `util::installed_package`, the
  `desc` files read here). `restart`: a choice's package installed after boot
  (`%INSTALLDATE%` > `/proc/stat` btime) whose module isn't in `/sys/module` → `to_use`; a module
  still loaded whose package is gone → `to_finish`.
