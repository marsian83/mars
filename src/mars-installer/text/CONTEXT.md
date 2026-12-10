# mars-installer-text

The installer's text front end: the whole install from a VT or a serial console, keyboard only.
It is a client of `mars-installd` like the graphical front end, with role `text`, and asks the
same questions in the same order with the same words.

```
mars-installer-text [--socket PATH] [--data DIR]
```

`--socket` defaults to `/run/mars-install/engine.sock`; point it at a fixture engine
(`mars-installd --fixture fixtures/windows-11-laptop.json --socket /tmp/f.sock`) to try it
without a disk. `--data` defaults to `/usr/share/mars/installer`; only its `themes/` is read.

## Layout

- `app/`: `Flow`, the whole front end as plain state. Keys, engine messages, Wi-Fi news and
  ticks go in; `Effect`s (send a request, order Wi-Fi, quit) and a `Page` come out. No terminal,
  socket or clock inside, so tests drive it directly. `app/pages/` holds one file per screen:
  its form, its key handling, what Enter does, and its page.
- `draw/`: turns a `Page` (title, line, rows, picture, status, key hints) into cells. Header on
  the first row, key hints on the last, status above them, the body scrolled to keep the focused
  row in view. The focused row is marked with `>` and reversed, so it reads without colour.
- `words/`: every word the front end shows. The GUI's words (`InstallerWords.qml` and
  `InstallerCodeWords.qml`) are copied as they are; only key hints and the takeover question
  are this front end's own.
- `engine_view.rs`: the engine's state (full state plus RFC 7396 patches, through
  `mars_core_proto::patch`) and its last plan, scan, strength, key and error.
- `catalog/`: keyboards, places, languages and themes read once at start.
- `main.rs`: three threads (keys, engine reader, nmcli worker) feed one channel; the main loop
  draws, waits up to 100 ms for an event, ticks, and reconnects every second while the engine
  is gone.

## Terminals

- `TERM` of vt52, vt100, vt102, vt220, ansi, dumb, or none: plain look. No colour, and every
  cell is folded to ASCII after drawing (`look::settle`), so a serial line never gets a byte it
  can't show. `NO_COLOR` drops colour only.
- Everything fits 80x24; longer lists scroll, and pickers show six matches at a time.
- The recovery key's QR code is drawn in half blocks beside the key only on a Unicode terminal
  with room for it (a 71-character key is 37 columns by 19 rows); otherwise the key shows as
  text alone.

## Takeover and resume

- When another window holds control, the front end shows the engine's progress and asks
  "Another installer window is open. Take over?"; `take_control` is sent only on Enter.
- On first control and state it places itself by the engine's phase: before Confirm at the
  start, after Confirm at the first question the engine still needs, while installing or after
  at the finish screen. Disk choices lock once confirmed.
- The engine sends the recovery key once, to whoever is in control then. A front end that takes
  over after that never gets it, so its recovery screen waits for a key that won't come. The
  engine needs to resend a held key on `take_control`.

## Repair

- `R` on the first screen and on the unfinished-install screen sends `repair start`. While the
  engine's phase is `repairing` the steps are the repair ones (`app/pages/repair*.rs`): the
  Mars installs found, unlock (one field for the passphrase or the recovery key), the actions,
  the undo points, the reinstall question and the running task. Back from the first of them
  sends `leave`; the actions page leaves with `L`. A front end that joins mid-repair opens at
  the task, the actions or the list, by what the state holds.
- An undo with "Restart when it's set up" sends `when: now`, then `restart` once the task is
  done. Undo point dates are shown in the live system's zone (UTC when it has none).
- Open a terminal: once `repair.terminal.argv` is in the state, the front end hands the VT to
  it and draws again when it ends. The key reader is parked first (`input::KeyGate`) so the
  command gets every key, raw mode and the alternate screen are left, and the command runs as
  a plain child. Interactive bash takes the terminal's foreground group for itself, so Ctrl+C
  there never reaches this process. The front end runs as `mars-live`, which can't enter the
  engine's mount namespace: the engine must hand back a command that user may run.
- The log is saved the same way as after a failed install (`app/pages/save_log.rs`). The
  engine refuses `rescan` while repairing, so a stick plugged in after Repair started isn't
  offered until Repair is left.

## Data

- Keyboards: `/usr/share/X11/xkb/rules/base.xml` paired with
  `/usr/share/systemd/kbd-model-map` for each layout's console keymap; a layout with no console
  keymap says it starts as US.
- Places: `/usr/share/zoneinfo/zone.tab` with country names from `iso3166.tab` (the GUI takes
  them from Qt, so a few read differently); the starting place is the `/etc/localtime` link.
- Languages: the GUI's twelve, kept to the ones `/usr/share/i18n/SUPPORTED` lists.

## What it leaves out

- The Copilot key question. The GUI catches the key's press; a VT or serial console passes no
  key codes for it (it reaches the terminal as nothing or as a plain modifier chord), so it
  can't be asked here. The engine doesn't require the answer.
- Wi-Fi when `/usr/bin/nmcli` is missing: the screen is skipped and not answered. With nmcli,
  it runs the GUI's commands; a password goes on nmcli's stdin, never its command line.
- The look screen offers theme names only, and is skipped when there are no themes.
- Ctrl+C quits the front end; the engine keeps running and another front end can take over.
- Account names drop accented letters instead of folding them to ASCII.
