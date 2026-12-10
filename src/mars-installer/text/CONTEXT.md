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

A hello the engine refuses (`proto_mismatch`) stops the front end on that refusal's words; it
sends nothing more. `T` on the first screen sends `try_mars`: the engine swaps the installer
session for the live desktop, which offers "Install Mars" again. This front end waits on tty2
either way, so there is no boot entry for it.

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
  `mars_core_proto::patch`) and its last plan, scan, strength, key and log targets. Failures,
  busy work and shrink checks are read from the state only, so a reconnect never shows a stale
  one. Everything is dropped when the engine goes away.
- `catalog/`: keyboards, places and languages as the engine's `catalog` fact lists them (the
  same lists it checks answers against), and the themes read once at start.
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
- On first control and state, and again when a failure clears (Retry or Cancel), it places
  itself by the engine's phase, `needs` and `finish_pressed`: before Confirm at the start, after
  Confirm at the first question the engine still needs, with a failure or while installing at
  the finish screen. Disk choices lock once confirmed. A refused Finish that names missing
  answers goes to the first of them. Whether the recovery key is saved is read from `needs`.
- While the state says the engine is busy, or a request that holds the page is out, Enter and
  Esc wait, so no reply lands on a page that was left.
- A failure offers exactly its actions: Enter for Retry, `C` cancel, `R` repair, `S` save the
  log, and Enter powers off when none of Retry, Cancel or Repair is offered. The log goes only
  to the engine's `log_targets`.

## Repair

- `R` on the first screen and on the unfinished-install screen sends `repair start`. While the
  engine's phase is `repairing` the steps are the repair ones (`app/pages/repair*.rs`): the
  Mars installs found, unlock (one field for the passphrase or the recovery key), the actions,
  the undo points, the reinstall question and the running task. Back from the first of them
  sends `leave`; the actions page leaves with `L`. A front end that joins mid-repair opens at
  the task, the actions or the list, by what the state holds.
- An undo with "Restart when it's set up" sends `when: now`, then `restart` once the task is
  done. Undo point dates are shown in the live system's zone (UTC when it has none).
- Open a terminal: the engine runs the root shell on a free VT of its own and switches to it.
  While `repair.terminal.open` holds, this front end only says which screen it is on and takes
  no keys but Ctrl+C; the engine switches back when the shell exits.
- The log is saved the same way as after a failed install (`app/pages/save_log.rs`). The
  engine refuses `rescan` while repairing, so a stick plugged in after Repair started isn't
  offered until Repair is left.

## Data

- Places name their country from `/usr/share/zoneinfo/iso3166.tab` by the engine's country
  code (the GUI takes the names from Qt, so a few read differently); times and offsets are
  worked out here. The starting place is the `/etc/localtime` link.
- A keyboard with no console keymap in the catalog says it starts as US.
- Languages: the GUI's twelve, kept to the ones the catalog's locales list.

## What it leaves out

- The Copilot key step. The GUI catches the key's press; a VT or serial console passes no key
  codes for it (it reaches the terminal as nothing or as a plain modifier chord), so it can't be
  asked here. The engine doesn't require the answer.
- Wi-Fi when `/usr/bin/nmcli` is missing: the screen is skipped and not answered. With nmcli,
  it runs the GUI's commands; a password goes on nmcli's stdin, never its command line.
- The look screen offers theme names only, and is skipped when there are no themes.
- Ctrl+C quits the front end; the engine keeps running and another front end can take over.
- Account and computer names: the engine suggests both (`suggest_names`) as the name is
  typed; an edited account name asks again for the computer name alone. The front end keeps no
  name rules of its own; the engine's refusal says what is wrong.
- "Use my password" sends `disk_passphrase_same_as_login`; the engine copies the password it
  holds. Passwords and passphrases are cleared once the install is done or failed, and request
  lines are zeroed after they are written.
