# vmtest

Drives the installer engine through real installs in QEMU and checks what reached the disks and
the firmware. It speaks the engine protocol as role `test` and never goes through a front end.

## Running

On the ISO builder (or any Arch machine with KVM):

    vmtest/run list
    vmtest/run blank-whole
    vmtest/run --tier 1
    vmtest/run fixtures windows-free

`run` checks its tools, builds `mars-vmtest` into `~/.cache/mars/vmtest/target` (or uses
`MARS_VMTEST_BIN`), picks the newest ISO in `/var/lib/mars-iso/out` (or `MARS_VMTEST_ISO`) and
writes each run's logs, screenshots, `results.json` and `timings.tsv` under
`~/.cache/mars/vmtest/out/run-<seconds>/`. Exit status: 0 all passed or skipped, 1 a case failed,
2 the harness itself couldn't run.

Host needs: `qemu-base`, `edk2-ovmf`, `libarchive` (bsdtar), `swtpm`, `rust`, `/dev/kvm`. For the
graphics runs also `qemu-hw-display-qxl`, `qemu-hw-display-virtio-gpu-gl`,
`qemu-hw-display-virtio-vga-gl`, `qemu-ui-egl-headless` and a render node in `/dev/dri`
(virtio-gl is skipped without one).

## How a run works

- **Live boots** take the kernel and initramfs out of the ISO and boot them directly, with a
  cpio of `guest/` appended to the initramfs. The `mars-live` hook copies it over the root
  (`/mars-iso/layer`), so any ISO works without a test build. `guest/` adds two services on
  virtio-serial ports: `agent` (runs shell scripts as root: JSON lines, bytes in hex) and
  `bridge` (the engine socket, `/run/mars-install/engine.sock`, on port `org.mars.install.test`).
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

`matrix.toml` holds three tables:

- `[[case]]`: a fixture, `prepare` scripts from `prepare/` run before the scan, expected
  `refused` codes per disk and option, then optionally a `plan` (`whole`, `free_space`, `shrink`
  with `partition` and `keep`), `answers` over `[defaults]`, and either `plan_refused`, `error`
  or `install` (what must hold after: `esp_may_add`, `firmware`, `neighbours`, `verify_files`,
  `identical_disks`, `secure_boot`).
- `[[cut]]`: an installing case, where to cut power (`before = STEP`, `phase = JOURNAL_PHASE` or
  `step` + `at_percent`), what the firmware must start afterwards, the unfinished stage and
  offers the engine must show, and the action to take.
- `[[graphics]]`: a display device and kernel words; passes when the named front end is up and
  the screen shows more than one colour.

## What the engine must provide

Cuts at `before` and `phase` points and the battery case use test hooks the engine reads only in
a test build:

- `/run/mars-install/test-hooks/pause` holds one line, `before <step>` or `phase <phase>`. The
  engine creates `/run/mars-install/test-hooks/paused` when it gets there, and waits.
- `/run/mars-install/test-hooks/power_supply/` stands in for `/sys/class/power_supply/`.

Cuts at `at_percent` need nothing from the engine: they follow its progress events.
