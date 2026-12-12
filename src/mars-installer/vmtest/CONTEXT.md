# vmtest

Drives the installer engine through real installs in QEMU and checks what reached the disks and
the firmware. It speaks the engine protocol as role `test` and never goes through a front end.

## Running

On the ISO builder (or any Arch machine with KVM):

    vmtest/run list
    vmtest/run blank-whole
    vmtest/run --tier 1
    vmtest/run --keep-disks blank-whole
    vmtest/run fixtures windows-free

`run` checks its tools, builds `mars-vmtest` into `~/.cache/mars/vmtest/target` (or uses
`MARS_VMTEST_BIN`) and the engine with its `test-hooks` feature into
`~/.cache/mars/vmtest/installd-target` (or uses `MARS_VMTEST_INSTALLD`), picks the newest ISO in `/var/lib/mars-iso/out` (or `MARS_VMTEST_ISO`) and
writes each run's logs, screenshots, `results.json` and `timings.tsv` under
`~/.cache/mars/vmtest/out/run-<seconds>/`. Exit status: 0 all passed or skipped, 1 a case failed,
2 the harness itself couldn't run. A case that passes (or is skipped) leaves no disk overlays,
firmware variables or TPM state behind; a failed one keeps them, and `--keep-disks` keeps them
always.

Host needs: `qemu-base`, `edk2-ovmf`, `libarchive` (bsdtar), `swtpm`, `rust`, `/dev/kvm`. For the
graphics runs also `qemu-hw-display-qxl`, `qemu-hw-display-virtio-gpu-gl`,
`qemu-hw-display-virtio-vga-gl`, `qemu-ui-egl-headless` and a render node in `/dev/dri`
(virtio-gl is skipped without one). For the Secure Boot firmware run also `virt-firmware`
(`virt-fw-vars`), for the tampered-medium run `libisoburn` (`xorriso`), and for the Ventoy run
`curl` (once, to fetch Ventoy's release into `~/.cache/mars/vmtest/ventoy/`); without them those
runs are skipped.

## How a run works

- **Live boots** take the kernel, initramfs and command line out of the ISO's signed boot image
  (the UKI `mars/boot/x86_64/mars-live.efi` on the ISO 9660 side, read with `bsdtar`; its
  `.linux`, `.initrd` and `.cmdline` sections) and boot them directly, with a cpio of `guest/`
  appended to the initramfs. The command line is the one a UEFI
  boot gets, `lockdown=integrity` included; a case's `kernel_words` go after it. The `mars-live`
  hook copies the cpio over the root (`/mars-iso/layer`). The cpio carries entries for `mars-iso/`
  and `mars-iso/layer/` themselves: the kernel makes no missing folders while it unpacks, so
  without them every file in it is dropped and the guest never starts its services. The cpio also carries the test build of `mars-installd` at
  `usr/lib/mars-installer/`, over the ISO's own, so the cut cases can pause while a release ISO
  never has the hooks; its file times are fixed, so the live cache's key (the ISO and the cpio's
  bytes) changes only when the guest files or the engine do. Only the newest live cache is kept.
  `guest/` adds two services on virtio-serial ports: `agent` (runs shell scripts as root: JSON
  lines, bytes in hex) and `bridge` (the engine socket, `/run/mars-install/engine.sock`, on port
  `org.mars.install.test`). A port reads as end-of-file while the host side isn't connected, so
  both open it non-blocking and wait for data rather than exit.
- **Firmware boots** (`[[firmware_boot]]`) start the ISO the way a person does: the firmware
  boots the medium (cdrom or USB, `bootindex=0`), with no `-kernel` and no guest layer. The only
  test code is a credential unit (`firmware-boot/`) that runs `guest/.../front-end gui` and prints
  `mars-vmtest: front end up` (or `down`) on ttyS0. With `keys = "microsoft"`, `virt-fw-vars
  --enroll-redhat --secure-boot` (Microsoft's KEK and db, Secure Boot on) rewrites the run's copy
  of the variables and the run uses the Secure Boot firmware; shim then refuses the MOK-signed
  GRUB until `mok.cer` is enrolled from the stick, which `menu` (keys and waits, through
  QMP) does in MokManager, a screenshot per step. `keys = "microsoft_with_mok"` also puts the
  `mok.cer` of the ISO (its ISO 9660 copy, the same bytes as the EFI partition's: build-iso checks)
  in shim's MokList (`virt-fw-vars --add-mok`), so shim starts GRUB, and GRUB the UKI, at once.
  With `tamper = "boot_image"` (only with `microsoft_with_mok`) the medium is a qcow2 overlay over
  the ISO with one byte of the UKI's `.cmdline` flipped (its place from `xorriso -find ...
  -exec report_lba`, checked against the byte read there); the run passes when GRUB's refusal
  (`Mars couldn't find its start-up files`, written by build-iso) reaches the serial line, which
  OVMF mirrors the console to, before the front end says anything: GRUB then waits on its prompt,
  so nothing starts. Whether shim itself prints `Verification failed` when it refuses an image
  GRUB hands it through its loader protocol is up to the shim version, so that line is only timed
  (`firmware_to_shim_refusal`) when it shows.
  With `install = { steps, passphrase }` the run goes on once the graphical installer is up: `steps` (`key`, QEMU key codes joined by `+`; `type`, text in the us layout; `wait_s`;
  `wait_for`, a serial mark) drive the release engine through the text installer on tty2, a
  screenshot per step. A second credential unit copies the engine's install log to ttyS0, and
  its step lines (`SECONDS STEP done`, `SECONDS STEP failed: ...`, whole lines only) say how the
  install ended: `finalize done`, or any step's `failed:`. A third (`firmware-boot/screen`)
  prints tty2's lines as they change (`mars-vmtest tty2: ...`), which is what a `wait_for`
  waits on: each page's first key waits for its title; `once_installed` steps
  are walked after the install ends. The installed disk then starts on the same firmware
  variables and passes when it is running with Secure Boot as the firmware had it (on with
  `keys`, off without), or off when the case sets `turn_secure_boot_off` (virt-fw-vars
  `--set-false SecureBootEnable`, as a person turns it off in the firmware's settings).
  With `stick` (only with `medium = "usb"`) the medium is a USB stick made for the run in a live
  boot (logs in `00-ventoy/` or `00-copy/`, `src/qemu/stick.rs`) on a blank qcow2 disk the ISO's
  size plus 512 MiB; the firmware boot then starts from that image alone, without the ISO.
  `stick = "ventoy"`: Ventoy's official Linux release, pinned by version and sha256 in
  `src/qemu/ventoy.rs` and downloaded once into the cache, runs its own `Ventoy2Disk.sh -I` on
  the disk, which then gets the ISO (read from the live medium, checked by the ISO's sha256 on
  the host) and a `ventoy.json` that starts it without a menu. The firmware starts Ventoy, Ventoy
  the ISO's loaders, and the `mars-live` hook finds the ISO file through `VentoyOsParam`.
  `stick = "file_copy"`: the stick Rufus's ISO mode makes of a hybrid ISO: one MBR partition
  (FAT32, type 0C, bootable) labelled with the ISO's label, holding the ISO 9660 side's files
  (copied from `/run/archiso/bootmnt`, then compared with `diff -r`). GRUB and archiso's hook
  find it by archiso's marker file, `boot/UUID.uuid`.
- **Installed boots** start the disks with no medium. The check units in `installed/` reach the
  installed system as SMBIOS credentials (`systemd.extra-unit.*`, `systemd.unit-dropin.*`), so
  nothing is written to the disk under test. They print `mars-vmtest: passphrase prompt` from
  the initramfs, then `mars-vmtest fact KEY=VALUE` lines and `mars-vmtest: checks done` on
  ttyS0. The passphrase is typed through QMP `send-key` in the answered keyboard layout.
- **Fixtures** (`fixtures/fixtures.toml`) are built once in a live boot by `lib.sh` plus their
  script, with the disks as `DISK_<NAME>` and stand-in loaders at `STANDIN_<NAME>`, and cached by
  the hash of their spec, `lib.sh`, the script and the snapshot tool. Each run gets qcow2 overlays
  and its own copy of the firmware variables.
- **Stand-ins** are tiny EFI programs that print `MARS-VMTEST standin NAME` and stop. Neighbours
  are started through `BootNext`, set from a live boot.
- **Snapshots** (`guest/.../snapshot`) record every partition's bytes, ESP files, optional
  manifest check (`vmtest-manifest.sha256` written by the fixture), and the firmware's boot
  variables. Partitions are matched by PARTUUID; entries the firmware makes itself are ignored.

## The matrix

`matrix.toml` holds four tables:

- `[[case]]`: a fixture, `prepare` scripts from `prepare/` run before the scan, expected
  `refused` codes per disk and option, then optionally a `plan` (`whole`, `free_space`, `shrink`
  with `partition` and `keep`), `answers` over `[defaults]`, and either `plan_refused`, `error`
  or `install` (what must hold after: `esp_may_add`, `firmware`, `neighbours`, `verify_files`,
  `identical_disks`, `secure_boot`).
- `[[cut]]`: an installing case, where to cut power (`before = STEP`, `phase = JOURNAL_PHASE` or
  `step` + `at_percent`), what the firmware must start afterwards, the unfinished stage and
  offers the engine must show, and the action to take.
- `[[graphics]]`: a display device and kernel words; passes when the named front end is up and
  the screen shows more than one colour. `gui` is the installer session's sway with a window;
  `text` is the text installer, which waits on tty2 in every mode, with the session not running
  and tty2 on screen.
- `[[firmware_boot]]`: a fixture, `medium`, optional `keys`, `menu`, `install`, `tamper` and
  `stick` (`ventoy` or `file_copy`); passes when the graphical installer comes up, with `install`
  when the installed disk starts too, and with `tamper` when GRUB refuses the changed UKI
  instead.

## What the engine must provide

Cuts at `before` and `phase` points and the battery case use test hooks the engine reads only in
a test build:

- `/run/mars-install/test-hooks/pause` holds one line, `before <step>` or `phase <phase>`. The
  engine creates `/run/mars-install/test-hooks/paused` when it gets there, and waits.
- `/run/mars-install/test-hooks/power_supply/` stands in for `/sys/class/power_supply/`.

Cuts at `at_percent` need nothing from the engine: they follow its progress events.
