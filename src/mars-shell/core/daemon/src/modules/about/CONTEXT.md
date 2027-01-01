# about

`about.read` (INTERFACE 3.25a) gathers the facts each time the About page opens; nothing is
kept or watched. The processor's model and cores are read by Activity's functions, the disk by
`util/disk_space.rs`, which Activity and Storage use too, the memory fallback by util/memory_info.rs: not copies.
Drivers uses `hardware_fixes`, `is_laptop` and the report's private words from here.

## The facts

- Model (`machine.rs`): firmware fills DMI with placeholders ("To be filled by O.E.M.", "System
  Product Name", "Default string"...), which count as missing. Vendors split the name
  differently: some put the marketing name in `product_family` and a model code in
  `product_name`, others the family alone ("XPS") in `product_family` and the full name in
  `product_name`. The one with more words wins, `product_name` on a tie. A desktop whose product
  name is only a code ("MS-7C37") is known by its motherboard, without the code in brackets
  (`is_board`), unless the board's name is a code too (an iMac, many mini PCs). A laptop never
  is, unless it names nothing else. Only world-readable files are
  read: the serials and the UUID are root-only.
- Firmware: `bios_version` whole, as the maker's site lists it. Its date is MM/DD/YYYY by the
  SMBIOS rule; only the month is told, and a date in another shape is not.
- Processor: the model split into a short name and a maker, without trademark signs, clock
  speeds or the graphics part's name. A maker other than Intel and AMD leaves the whole name.
- Graphics: each PCI graphics card. An AMD chip's name comes from libdrm's `amdgpu.ids`
  (device and revision, so one PCI id with several products is told apart), else from `pci.ids`,
  shortened to the bracketed name without memory sizes and slashes; several products in one
  bracket stay, since the id doesn't say which. `built_in`: Intel's fixed slot 00:02.0, and for AMD
  the voltage sensor only a processor's graphics have. The built-in one is listed first.
- Memory: online memory blocks times their size, not `MemTotal`, which leaves out what firmware
  and the kernel keep (a 32 GB machine reports about 31 GB). `MemTotal` only where
  `/sys/devices/system/memory` can't be read.
- Disk: `DiskSpace`, the root filesystem, free as `f_bavail` (what a user can still write).
- Mars version: `{version, changes, deployed}` either way. In a dev prefix (one holding
  `$MARS_PREFIX/share/mars/dev-checkout`), what `setup.sh` deployed,
  `~/.local/state/mars/deployed` ("SHORT-HASH[+changes] EPOCH", written at the end of each run;
  `+changes` when the tree differed from HEAD), so the time is `deployed`, when it was updated.
  Otherwise (an installed package, where that file may be left from a checkout the machine no
  longer runs) core's own build id (`hub::build_id`: `MARS_BUILD` at compile time, the
  package's version), `deployed` null.
  Nothing runs git: an installed Mars has no checkout.
- OS: `/etc/os-release` (Mars installs its own, docs/adr/0001), else `/usr/lib/os-release`;
  version is `VERSION`, else `VERSION_ID`, else `BUILD_ID`.
- Hyprland: `j/version` on its socket; `null` outside Hyprland.

## The computer's name

- Shown: the pretty name in `/etc/machine-info`, else `/etc/hostname`, else the kernel's. Read
  from the files, so opening the page doesn't start systemd-hostnamed.
- `about.rename` keeps what was typed as the pretty name and makes the network name from it:
  lower case, accents dropped, everything else a dash. It is set first and only when it
  differs, so a name that changes in its capitals asks once and touches nothing else. A name with
  no letter a network takes (all Japanese, say) leaves the network name as it was.
- Nothing writes the name into `/etc/hosts`: `nss-myhostname` answers for it, so `sudo` works at
  once. A Chromium browser that is open keeps opening windows; one that crashed under the old name
  asks to unlock its profile, because its lock names the computer.
- hostnamed waits 25 s for polkit, less than some people need for a password. So core asks polkit
  itself first (util/permission.rs, up to 2 min) and calls hostnamed with the answer in hand:
  `set-static-hostname` implies `set-machine-info`, so one password covers both names. A dismissed
  password is `denied`. When the second name is refused, the first is put back.
- Bluetooth follows hostnamed by itself. mars-link follows the pretty name and tells it to
  phones as they pair; a phone paired earlier keeps the name it was told.

## Hardware fixes

`hardware_fixes::installed` pairs the markers `mars-hw` leaves in `/usr/lib/mars/hw/fixes/ID`
with `part` and `summary` in `$MARS_PREFIX/share/mars/hw/ID.toml` (src/mars-hw/CONTEXT.md). A
marker whose table has gone or has no words is left out.

## Report a Problem

- Nothing is sent from here. `about.report` collects, `about.report_text` puts the parts the
  user kept together, the page shows it, and the user posts it on GitHub or keeps the file.
- `private_words` gathers what `mars-redaction` (core/redaction) hides: accounts, their full
  names, this computer's names (its Bluetooth one and those earlier in the journal), the Wi-Fi
  networks and Bluetooth devices the services know, the hotspots made here, phones by both of
  their names, serial numbers in sysfs. Drivers' report reads the same. What the user types goes
  through it too, with the names kept from when the report opened: asking the services and the
  journal again at each pause in the typing took up to seconds on a busy computer. Only a list
  that iwd or BlueZ didn't answer for in time is read again, and then hides its names in the
  errors shown before too.
- Errors are the journal's `err` lines since the start, newest first, the same message counted
  once whatever its numbers. Reading stops after 5 s or 20000 lines: a start can hold
  millions of characters of one repeated line. `timeout` keeps the 5 s, so a journal that says
  nothing can't hold the report. `--all`, because journalctl leaves out a message over 4096
  bytes, and a crash with its stack is longer. Without the journal's group only the user's own
  messages can be read, and `whole_log` says so.
- Paths under a home or a drive and web addresses are cut to what helps (`places.rs`): file names
  tell more about a person than their account name does. They are cut after the names are hidden,
  so an address can hold a `<placeholder>`.
- The link opens GitHub's new issue page filled in. Someone signed out is sent to a sign-in page
  whose own link holds this one encoded once more, and GitHub answers that with error 500 from
  about 6700 characters (measured 2026-12-25). So that longer link is what stays under 6000: older
  errors are dropped first, and the whole body is on the clipboard.
