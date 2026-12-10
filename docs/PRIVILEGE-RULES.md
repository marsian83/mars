# Privilege rules

Any program the user runs (a browser exploit, a bad npm package, an editor plugin) runs as the
user. Nothing this repo installs may let such a program run code as root, or act as root,
without a password typed at the seat. Read this before touching anything below.

## What counts

- `root/`: apply.sh, `etc/mars/` helpers, polkit, sudoers, udev, system units
- group membership (`gpasswd`, `usermod`, `groupadd`)
- `packages.txt` lines that add a daemon, a socket or a setuid binary
- a socket, D-Bus service or file that a root process listens on or reads

## Groups

These are passwordless root. Never add the user to one from `setup.sh` or `apply.sh`:

- `docker` (`docker run -v /:/host`), `lxd`, `incus-admin`, `libvirt` (qemu:///system disks
  on host paths), `disk` (raw block devices), `root`. Containers and VMs use `sudo docker`,
  rootless Docker/Podman, or `qemu:///session`.
- `wheel` is the admin group: polkit and sudo ask its members for their own password. Every
  passwordless grant to wheel (a polkit `YES`, a wheel-only socket) is a root route and follows
  these rules. No `NOPASSWD` sudo rule, ever.

These don't give root directly but read (or, for `input`, also inject) what the user does.
Add one only with the reason
written next to its check in apply.sh, after trying a narrower grant (a `uaccess` udev rule
for one device, or a root helper that hands over only the events needed):

- `input` reads every keystroke, sudo password included, and can type into any window through
  `/dev/uinput`, a root terminal too: close to root. Accepted today for key sounds and
  the bar's swipe pill (apply.sh says so); moving those to a helper would remove it.
- `adm`, `systemd-journal` (all logs), `wireshark` (all traffic).
- `network` (iwd over D-Bus: Wi-Fi only) is fine; apply.sh adds it for non-admin owners.
- Every group Mars adds the owner to goes through apply.sh's `added_on_purpose`, which runs
  `/usr/lib/mars/root/tripwire add USER GROUP`: the add and its record as known in one hold of the
  tripwire's lock. Any other add is put to the person as a question (Confirm or Undo), so a
  plain `gpasswd -a` here would ask them about Mars's own change.

## Polkit

- A rule that returns `YES` names exact units, or a template whose instances only root can
  create (50-mars-vpn.rules: `wg-quick@NAME` starts only profiles in root's `/etc/wireguard`,
  and its regex keeps `/` out of the name), and requires
  `subject.local && subject.active` (the seat, not SSH or another VT).
- A per-user template (`thing@USER.service`) checks that the instance equals `subject.user`.
- Without a password, only fixed code with fixed arguments: start or stop a named unit, flip
  a switch. Input that can name a command, a path root opens, or a unit asks for an admin.
  Plain data checked against an allow-list (a Wi-Fi name and password) is fine. A WireGuard
  config, a systemd unit and a pacman hook can all run commands as root.
- What weakens the machine for everyone (kill switch off, a port opened) needs an admin
  (wheel at the seat may do it without a password); what only adds protection need not.
- `.policy` files: `allow_active` is never `yes`. `auth_admin_keep` lets every process of the
  session repeat that action for five minutes, so it is only for actions that take no path or
  command and can't weaken the machine. Installing a signed repo package by name is fine;
  removing one (a firewall, the locker) is not: `remove` takes `auth_admin`.

## Root helpers (`root/etc/mars/`, pkexec, sockets, D-Bus services)

- Never open a path the caller named as root. Take the bytes on stdin, or open the file with
  the caller's uid (`setresuid`, as the hotspot does) and `O_NOFOLLOW`.
- Check every argument against an allow-list; reject, don't sanitise.
- Never pass caller text to a shell (`eval`, `sh -c "$x"`).
- Set `PATH` yourself and ignore `HOME`, `XDG_*`, `LD_*` and `PYTHON*` from the caller; never
  `sudo -E` or `SETENV`. Python runs with `-I`.
- A root socket limits who connects (socket group and mode, or `SO_PEERCRED`), returns only
  what it must, and rate-limits (`PollLimitIntervalSec=`/`PollLimitBurst=`, or in the helper).
  A D-Bus system service allows only its exact methods in its bus policy and asks polkit by
  bus name, never by PID.
- Each new behaviour gets a hostile-input test in `tests/root-helpers/`.

## Files, devices, units

- Anything root executes or sources is root-owned and not user-writable, parent folders
  included. Never point a system unit, hook or timer at code in `~/` or `/tmp`. Root reads a
  user's file only as plain data, opened with their uid and `O_NOFOLLOW` (see above).
- No fixed names in `/tmp` or `/run/user`; use `mktemp`, `RuntimeDirectory=` or `PrivateTmp=`.
- udev grants with `TAG+="uaccess"` or one group on one attribute (70-mars-power.rules),
  never `MODE="0666"`.
- sysfs/debugfs files the kernel keeps root-only (RAPL `energy_uj`, which leaks secrets
  through power use) stay that way; read them through a helper.
- New system services start from `NoNewPrivileges=yes`, `ProtectSystem=strict`,
  `ProtectHome=read-only` and loosen only what they need. Units that run the user's session
  (`mars-session@`) are exempt.
- No setuid or setcap binaries.

## What this does not stop

A program running as the user can already edit `~/stow` (root/, packages.txt) before the next
apply.sh, or wrap `sudo` in `~/.zshrc`. These rules close passwordless routes; they are not a
sandbox. Don't add a route that makes this worse, such as root running something from `~/`
without the password prompt in between.

## Check

```sh
grep -rn 'NOPASSWD\|SETENV\|sudo -E' root/ setup.sh
grep -n 'gpasswd\|usermod -[aG]\|groupadd' root/apply.sh setup.sh
grep -rn 'allow_active>yes\|auth_admin_keep' root/   # keep: no path, can't weaken?
grep -rnE 'MODE:?="0?6[67]6|chmod [0-7]*[2367]\b|chmod [ao]\+w' root/etc/udev
grep -rn 'SocketMode=0666' root/etc/systemd   # each: rate-limited, returns only what it must?
grep -rn 'Result.YES' root/etc/polkit-1   # each one: exact unit, seat-only?
grep -rn 'chmod [ug]*+s\|setcap' root/ setup.sh
```

Last question before finishing: could a program running as the user, with no password, use
this to run code as root, read another user's data, or read what the user types? If yes or
unsure, it asks for the password or doesn't ship.
