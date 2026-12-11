# drivers: Settings > Drivers

Core reads what drives each device and what else could; installs and removes go through the
Store (its planner, lock, job and helper). The root side (a pacman hook, a modprobe mask, a
boot unit) owns the trial and the way back; this file is the contract between them.

## Topic `drivers` (state, only while followed)

```
{ready: b, summary: s, online: b, restart: "none"|"to_use"|"to_finish",
 trial: trial|null, off: off|null,
 groups: [{kind: "graphics"|"network"|"sound"|"processor", devices: [device]}]}
device = {id: "pci:0000:01:00.0"|"cpu", name: s, driver: s,   (the "now" line, in words)
          note: s|null, choices: [choice]}
choice = {id: "builtin"|"nvidia"|"wl"|"microcode", label: s, why: s, warn: s|null,
          in_use: b, installed: b, recommended: b, part_of_mars: b,
          restart: "none"|"to_use"|"to_finish",
          action: "use"|"install"|"remove"|null, unavailable: s|null}
trial = {device: "pci:…", to: s (module), from: s (module), boots: n, started: n (unix s),
         bound: b (to is bound to the device now)}
off   = {why: "unkept"|"session_failed"|"no_module"|"by_hand", kernel: s|null, at: n}
```

- `summary`: "Everything here works with the drivers built into Mars." / "One driver is
  recommended for this computer." / "Restart to finish changing drivers." (restart wins).
- `online` false: every `action` is still listed; the page disables it with "Connect to the
  internet to change drivers" (a remove works offline, so only installs are disabled).
- Only groups with a device are listed. A device has choices only when there is something to
  choose; `driver` always says what drives it now ("Built-in driver (i915)", "NVIDIA driver
  620.73", "No driver", "Built-in driver, firmware missing").
- `action`: `install` on a choice whose packages are missing; `remove` on an installed choice
  other than builtin; `use` on builtin while another choice is installed (the same plan as that
  choice's remove); null otherwise. An installed choice that isn't loaded yet needs a restart,
  not a button (`restart: to_use`).
- Nothing is read or watched while no one follows. While followed, core reads again when
  pacman's `db.lck` is deleted, when `trial` or `off` change, and when networkd's
  `OnlineState` changes (`offline` is offline; networkd unreachable counts as online, so the
  buttons never lock for want of a signal).

## Topic `drivers.trial` (state, always)

`{trial: trial|null, off: off|null}`: the same two values, from an inotify on
`/var/lib/mars-drivers`, so the notice needs no page. While `trial` is set, core posts a
critical notice once per trial per core run (key `mars-drivers-trial`, so it stays until
answered) and withdraws it when `trial` goes: "Trying NVIDIA's driver. Keep it?" with Keep and Go back, or, while the driver is
not bound, "NVIDIA's driver didn't start." with Go back only. Answers come back as
`drivers.note_answered {id, key}`: Keep runs `drivers.keep`, Go back opens Settings > Drivers.

## Commands

- `drivers.plan {device, choice}` → `{plan}`: works out the packages (below) and asks the Store
  `store.plan {kind: "packages", title, install: [names]}` or `{…, remove: [names]}`. The
  answer is the Store's plan, run with `store.run {plan}` and followed on `store.job`. Follow
  `store.job` before asking: following it is what keeps a Store backend without the window.
  Errors: `not_found` (no such device or choice), `refused` (the choice can't be used: its
  `unavailable`), the Store's codes.
- `drivers.keep {}` *acts* → `{}`: `systemctl start --no-ask-password mars-drivers-keep.service`;
  `refused` while the trial's driver isn't bound (Keep would keep a driver that didn't start).
- Go back is `drivers.plan {device, choice: "builtin"}`: the remove of the trial's packages,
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
  removes the last provider deletes `trial` and `off`.
- An installed kernel, here and in core alike, is a `/usr/lib/modules/KVER` folder with a
  `vmlinuz` that a package owns (pacman's local db lists it), one per `pkgbase`; a folder left
  behind for the running kernel isn't one.
- `boots` counts boots that started with the trial in place: the boot unit (before
  `systemd-modules-load` and `systemd-udev-trigger`) adds one. When the new value is 2 it applies the mask (`why=unkept`)
  and deletes `trial`, on that same boot. So the restart after the install is boot 1 (the
  trial), and one more restart without Keep goes back: the sheet says "If the screen stays dark,
  restart once more and Mars goes back to the built-in driver."
- `mars-session@`'s OnFailure applies the mask and restarts (`why=session_failed`), only once
  the trial has booted (`boots` >= 1) and `device` is bound to `to`; otherwise it does nothing.
- `mars-drivers-keep.service` deletes `trial`; the active local session may start it without a
  password (polkit rule). Nothing keeps by itself.

`off` (0644), present while the mask applies:
```
why=unkept
kernel=
at=1765000000
```
- `why`: `unkept` (boot counter), `session_failed` (OnFailure), `no_module` (the hook found an
  installed kernel without the module; `kernel` names it), `by_hand` (`mars-drivers off` on a
  TTY). The hook removes `off` once every kernel has the module again only when `why` is
  `no_module`; any other `off` stays until Go back removes the packages or `mars-drivers on`.
- The modprobe files follow the state and live in `/run/modprobe.d` (mkinitcpio's `modconf`
  copies `/etc/modprobe.d` and `/usr/lib/modprobe.d` into the boot image, not `/run`; nothing
  in `/etc/modprobe.d` is ever written). Each change to the state writes them at once, and the
  boot unit writes them again from the state on every boot. `off` →
  `mars-drivers-off.conf` (blacklists `nvidia nvidia_drm nvidia_modeset nvidia_uvm` and
  `install M /bin/false` for each). `off`, or `nvidia-utils` installed without an
  `NVIDIA-MODULE` provider (Go back keeps it when something else needs it) → an empty
  `nvidia-utils.conf` in place of the package's nouveau blacklist in `/usr/lib/modprobe.d`.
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
  name. Nothing else under the device is read: `power/` is never touched, so a
  sleeping NVIDIA card stays asleep. Groups by class: 0x0300/0x0302 graphics, 0x0280 network,
  0x0401/0x0403 sound; Bluetooth (USB) isn't listed. Names from hwdata's `pci.ids`, the
  bracketed name as About shows it. A hybrid is a machine with more than one graphics function.
- NVIDIA cut: device id >= 0x1e00 (Turing on) on a display-class function gets the NVIDIA
  choice; older ones get none and the note "NVIDIA no longer makes a driver Mars can use for
  this card." Recommended on every Turing+ card (owner); `warn` on a hybrid (another GPU in the
  machine): "Uses more battery: apps that use graphics can wake the NVIDIA card."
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
  wl choices are `unavailable`: "This system only loads signed drivers".
- Broadcom `wl`: the only hand table (`out_of_tree.rs`), because Arch packages carry no
  modalias data. Offered for a Broadcom 0x0280 function with no bound driver whose `modalias`
  no pattern of the running kernel's `modules.alias` matches (`*` and `?` only; read only for
  such a function), and for the chips only `wl` drives (14e4:4365 BCM43142, 43a0 BCM4360,
  43b1 BCM4352; b43 and brcmsmac don't, and brcmfmac has no PCI id for them) also while
  `bcma-pci-bridge` holds them, which binds them without bringing up the radio. Packages:
  `broadcom-wl` when every kernel is `linux`, else `broadcom-wl-dkms` + headers (they conflict).
- Firmware: `linux-firmware` and `sof-firmware` are part of Mars (packages.txt). A device whose
  driver logged "Direct firmware load for FILE failed" this boot (`journalctl --dmesg --boot
  --grep`, once per page open; the journal is readable by `wheel`) says "Built-in driver
  (MODULE), firmware missing"; no package is offered. Unchecked on real hardware: a driver
  that tries newer firmware names first and logs each miss with the warning variant would
  show as missing too.
- Microcode: `intel-ucode`/`amd-ucode` by `/proc/cpuinfo`'s vendor, as an install choice when
  missing.
- Installed packages and versions from pacman's local db (`MARS_STORE_PACMAN_DB` as the Store
  reads it, else `/var/lib/pacman`; its folders listed by `util::installed_package`, the
  `desc` files read here). `restart`: a choice's package installed after boot
  (`%INSTALLDATE%` > `/proc/stat` btime) whose module isn't in `/sys/module` → `to_use`; a module
  still loaded whose package is gone → `to_finish`.
