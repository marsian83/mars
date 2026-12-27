# tools

## The rig's box (rig, rigbox.py)

What the rig starts runs in a box (`tools/rigbox.py`: bubblewrap, and Landlock for signals), so a
setting changed in it, whatever the page or program, is gone with it:

- The disk is read-only, and a drive plugged in later doesn't appear in it (a mount that followed
  the machine's would come writable). The home folder is an overlay and `/tmp` an empty folder: a
  write there succeeds and is thrown away, so a window (`rig app`) doesn't see what core wrote to
  `~/.local`. An overlay can't cover a folder with something mounted in it, so with a drive mounted
  in the home folder the rig says so and stops. Only the rig's folder
  (`$XDG_RUNTIME_DIR/mars-rig/SLOT`) is really written.
- `~/.config` is the rig's own `config/`, a copy of the parts the shell shows (`CONFIG` in
  `rigbox.py`, no passwords, calendars or browser profile, so the launcher finds no pages or
  projects). A page that needs another part gets it added there. `rig down` deletes the copy. A link
  inside a copied folder stays a link, so what it leads to reads and can't be written.
- The session is out of reach: `$XDG_RUNTIME_DIR` holds only the rig's folder, so no Hyprland, no
  user systemd, no sound server, and its bus (`bus` in the rig's folder) starts its own dconf.
  No camera, sound card or other device but the graphics card, no signal to a program outside, and
  no `sudo` or `pkexec`.
- Still reachable, because pages read through them: the system bus, Mars's root helpers
  (`/run/mars/*.sock`), other system sockets under `/run` and the network. There only core's observe
  mode refuses a change, so a rig's core gets no `--allow`.
- X is reachable too, because the offscreen platform needs it for OpenGL. Only `mars-ui` is told
  the `DISPLAY`: a program the bus starts would otherwise open its window on the real screen.
- A program that makes a sandbox of its own (`mars-box`, GTK's image loader) can't start in the box.

`tools/rigbox_test.py` tries each way out, and `tools/rigsettings_test.py` changes settings through
a core that acts, both on a made-up home.

## git

In a hook git sets `GIT_DIR`, and every git started from there works on that repository, whatever
`-C` says. `tools/slot` would then reset and commit in it. So a Python tool starts git through
`repogit.git`, which leaves git's variables out, and a script unsets them first
(`git rev-parse --local-env-vars` lists them), as `tools/check` does.
