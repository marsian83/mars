# mars-installer-text

The installer's text front end: the whole install from a VT or a serial console, keyboard only.
It is a client of `mars-installd` like the graphical front end, with role `text`, and asks the
same questions in the same order with the same words.

```
mars-installer-text [--socket PATH]
```

`--socket` defaults to `/run/mars-install/engine.sock`; point it at a fixture engine
(`mars-installd --fixture fixtures/windows-11-laptop.json --socket /tmp/f.sock`) to try it
without a disk. Every list it offers (keyboards, places, locales, themes) comes from the
engine's `catalog`, so it reads no data files of its own.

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
  `InstallerCodeWords.qml`) are copied as they are; only key hints, the takeover question and
  the Wi-Fi words the GUI lacks (no Wi-Fi, a refused or timed-out join) are this front end's own.
- `engine_view.rs`: the engine's state (full state plus RFC 7396 patches, through
  `mars_core_proto::patch`) and its last plan, scan, strength, key and log targets. Failures,
  busy work and shrink checks are read from the state only, so a reconnect never shows a stale
  one. Everything is dropped when the engine goes away.
- `catalog/`: keyboards, places, languages and themes as the engine's `catalog` fact lists
  them (the same lists it checks answers against).
- `app/refill.rs`: fills the forms from the state's `answer_values`, the non-secret values the
  engine recorded.
- `wifi/`: iwd over D-Bus. One `wifi` thread runs a current-thread tokio runtime; `Flow`'s
  orders reach it on a tokio channel and its news joins the main channel as `Event::Wifi`.
  While the page is shown it lists the first station's networks every 5 s from
  `GetManagedObjects` and `GetOrderedNetworks` (open and psk only, one row per name), asks
  for a scan, and switches on a device that is off. No station, or no iwd, reads "No Wi-Fi
  found."; every call has a time limit and the bus is opened again once it is lost. When the
  highlighted network leaves the list the highlight goes to the first row, and the next Space
  only accepts that: it never joins a network the person hadn't highlighted.
- `main.rs`: three threads (keys, engine reader, Wi-Fi) feed one channel; the main loop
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
  answers goes to the first of them. Whether the recovery key is saved is read from `needs`;
  when it no longer holds `recovery_key_saved`, Enter on the key just goes on.
- Placing fills every form from `answer_values`. Esc sends nothing: it fills the page it leaves
  again from `answer_values` and clears that page's secrets (the same rule as the GUI's Back),
  so an unsent edit is dropped. Review and Confirm are built from what the engine holds
  (`answer_values`, the answers' status, the plan), never from the forms: a Review value shows
  only for a valid answer, with the recorded id when the catalog can't name it; Confirm's title,
  sizes and typed word come from the plan's root partition and `beside.shrink`, and both name
  the shrunk partition the same way.
- A reply always clears the secrets it carried and shows its result (a saved log, a refused
  field); only moving on waits for the step that sent it to still be shown, so one that lands
  after the engine moved the page (a failure, a cancel) moves nothing.
- The account is kept when its names equal the engine's `user` and that answer is valid: then
  Enter goes on without the password. Any other change needs the password typed twice again.
  The login password is cleared once the engine accepts it, so "Use my password" asks
  `check_passphrase{same_as_login}` to measure the stored one and sends
  `disk_passphrase_same_as_login{accept_weak}`. A login password the start screen can't type
  can't be used: the page says so and Enter waits. A weak or untypable passphrase shows each
  warning that applies, and the second Enter accepts exactly those. A passphrase of its own the
  engine already holds as valid goes on with an empty field, sending nothing.
- `TextField` keeps its text in one zeroed-on-drop buffer of fixed capacity and refuses input
  past it, so typing never leaves a copy of a secret in a freed allocation.
- While the state says the engine is busy, or a request that holds the page is out, Enter and
  Esc wait, so no reply lands on a page that was left.
- Ctrl+X cancels the install whenever the state's `can_cancel` holds after Confirm (the
  questions and the finish wait), and on a failure that offers Cancel. It asks first: the
  status line asks, and a second Ctrl+X or Enter sends `cancel`; any other key drops the
  question. A failure's Enter is Retry, else Cancel (then the Ctrl+X hint is left out), else
  power off; `S` saves the log, only to the engine's `log_targets`. Cancel is a control chord
  because the question pages type letters.

## Repair

- `R` on the first screen and on the unfinished-install screen sends `repair start`. While the
  engine's phase is `repairing` the steps are the repair ones (`app/pages/repair*.rs`): the
  Mars installs found, unlock (one field for the passphrase or the recovery key), the actions,
  the undo points, the reinstall question and the running task. Back from the first of them
  sends `leave`; the actions page leaves with `L`. A front end that joins mid-repair opens at
  the task, the actions or the list, by what the state holds.
- An undo with "Restart when it's set up" sends `when: now`; the engine restarts the machine
  itself once it is done, so the finished task says "Restarting…" and offers neither Restart
  nor Back. So does any task while the state's `busy` is `power`. Undo point dates are shown in the live system's zone (UTC when it
  has none).
- Open a terminal: the engine runs the root shell on a free VT of its own and switches to it.
  While `repair.terminal.open` holds, this front end says which screen it is on and takes only
  Enter (`close_terminal`, which ends the shell's whole scope) and Ctrl+C; the engine switches
  back when the shell exits. A close that left Mars mounted shows `repair.terminal.failed` on
  the actions page.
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
- Wi-Fi when `/sys/class/ieee80211` names no radio: the screen is skipped and not answered.
  A join finds the network by name, registers the agent (`net.connman.iwd.Agent`) and calls
  `Connect`. The password is held only for that join and handed out once, to the agent's
  `RequestPassphrase` for that network; any other question is refused. Esc stops a join and
  a minute ends it, both through `Station.Disconnect`. Out of range, wrong password, refused
  and timed out come back apart. Enterprise and WEP networks are left out.
- The look screen offers theme names only, and is skipped when there are no themes.
- Ctrl+C quits the front end; the engine keeps running and another front end can take over.
- Account and computer names: the engine suggests both (`suggest_names`) as the name is
  typed; an edited account name asks again for the computer name alone. The front end keeps no
  name rules of its own; the engine's refusal says what is wrong.
- "Use my password" sends `disk_passphrase_same_as_login`; the engine copies the password it
  holds. Passwords and passphrases are cleared once the install is done or failed, and request
  lines are zeroed after they are written.
