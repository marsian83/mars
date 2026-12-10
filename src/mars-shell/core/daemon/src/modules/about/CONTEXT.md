# about

`about.read` (INTERFACE 3.25a) gathers the facts each time the About page opens; nothing is
kept or watched. CPU model, cores and graphics come from Activity's `Specs`, the disk from its
`RootSpace` (activity/summary.rs), the memory fallback from activity/memory_info.rs: not copies.

- Device name: firmware fills DMI with placeholders ("To be filled by O.E.M.", "System Product
  Name", "Default string"...), which count as missing. Vendors split the name differently:
  some put the marketing name in `product_family` and a model code in `product_name`, others
  the family alone ("XPS") in `product_family` and the full name in `product_name`. The one
  with more words wins, `product_name` on a tie; `board_name` when neither is real (a desktop
  board). Only world-readable files are read: the serials and the UUID are root-only and are
  never shown.
- Graphics: `Specs.gpus`, every `/sys/class/drm/cardN` with a PCI id named in hwdata's `pci.ids`; a name
  written "Codename [Marketing name]" shows the bracketed part. A card with no PCI id (simpledrm)
  or no `pci.ids` gives nothing.
- Memory: online memory blocks times their size, not `MemTotal`, which leaves out what firmware
  and the kernel keep (a 32 GB machine reports about 31 GB). `MemTotal` only where
  `/sys/devices/system/memory` can't be read.
- Disk: `RootSpace`, the root filesystem, free as `f_bavail` (what a user can still write).
- Mars version: `{version, changes, deployed}` either way. In a dev prefix (one holding
  `$MARS_PREFIX/share/mars/dev-checkout`), what `setup.sh` deployed,
  `~/.local/state/mars/deployed` ("SHORT-HASH[+changes] EPOCH", written at the end of each run;
  `+changes` when the tree differed from HEAD), so the time is `deployed`, when it was updated.
  Otherwise (an installed package, where that file may be left from a checkout the machine no
  longer runs) core's own build id (`hub::build_id`: `MARS_BUILD` at compile time, the
  package's version), `deployed` null.
  Nothing runs git: an installed Mars has no checkout.
- Hardware reads all of Activity's `Specs` (its NPU and disk model too, unshown here): `Specs`
  has no way to read only some parts without a parameter nobody else needs.
- OS: `/etc/os-release` (Mars installs its own, docs/adr/0001), else `/usr/lib/os-release`;
  version is `VERSION`, else `VERSION_ID`, else `BUILD_ID` (Mars has only `BUILD_ID=rolling`).
- Hyprland: `j/version` on its socket; `null` outside Hyprland.
