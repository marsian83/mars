# Goldens

Each `NAME.jsonl` holds expected outputs recorded from the old shell on made-up data. They are
frozen data: the Rust tests read them, and nobody edits one to make a test pass. Two scripts
here write data files the Rust code reads (`make_unicode.py`, `snap_sysroot.py`, below).

The modules whose goldens are not described here (audio, bluetooth, dictate, inbox*, media,
media_bar, notify, osd, power, power_daemon, vpn, wifi) name theirs in their own CONTEXT.md.

## media_panel.jsonl

The cover accent on images made by formula (never a cover), carried as hex with the palette the
quantizer gave; the wave's band levels from made-up cava lines; the hidden sources on a stand-in
set of players with made-up endpoints, streams and a process tree.

## emoji.jsonl, emoji_place.jsonl

- `emoji.jsonl`: over the repo's real `emoji.tsv` and `kaomoji.tsv` (the Rust test reads the
  same files from the repo): the words, score, frecency and state loading; the picker's sections
  and frequent row for every tab, with and without a search; the Kitchen's, with a small
  made-up mash-up table carried in the case (some partners not in the data, as in the real
  list); and emoji matching. The clock is frozen. A state is recorded once as an `a state`
  case; the cases after it name it by `n`. The state includes a glyph that isn't in the data on
  purpose. A `state` case that failed when recorded is marked `raised`.
- `emoji_place.jsonl`: `place` cases run the picker's placement with made-up Hyprland answers
  (monitors at offsets, scales and turned; caret known, active without a place, none, or the
  plugin missing, which Hyprland answers with text that isn't JSON; a window or none; the
  pointer inside it, outside, or unknown; sometimes no answer at all). The picker sizes include
  the ui's. `has` cases are the Kitchen's availability for every emoji with no list and a
  made-up one; `sticker` cases its file names and URLs.

## clipboard.jsonl, clipboard_svg.jsonl

- `clipboard.jsonl`: made-up `cliphist list` lines (never anyone's history) through the
  classifier, the items, the cache path, and the rows' text and matching. Copied files point
  into a tree that was at a fixed path when they were recorded, because the file kind asks the
  disk: the first line of the golden lists the tree, and the Rust test answers from that list.
  HOME is a fixed path so the `~` rows are stable.
- `clipboard_svg.jsonl`: thumbnails of made-up SVG files (pixels, other units, a viewBox alone,
  wide, tall, tiny, broken); each case is the SVG's text and the thumbnail's size, or null where
  GdkPixbuf can't read it.

## Data scripts

- `make_unicode.py` writes `daemon/src/modules/media/unicode.tsv`: the Unicode rules media's
  text logic relies on, from Python's unicodedata:
  `A start end` runs where `str.isalnum()` is true (hex), `F cp seq` `str.casefold()`
  where it isn't the character itself, `D cp seq` NFKD where it changes the character (Hangul
  syllables left out: they decompose by formula).
- `snap_sysroot.py DIR` records a machine's power sysfs files as a fake root for the power
  tests (`MARS_SYSROOT`). Read-only: only the small text files the power panel
  and the bar's battery source read; the battery's serial is blanked.

## spawn.jsonl, record.jsonl, setup.jsonl

- `spawn.jsonl`: the launch command for each call site (Sound Settings, the calendar's Google
  link, a link, a desktop entry and an action of one, a plain command), recorded with nothing
  started, next to the command the ui sends core for the same thing; each with uwsm-app
  installed and without. Core starts apps in its own scopes, so tests compare only the uwsm-app
  cases: the command after `uwsm-app --` is what core runs, in a scope. Plus what the host takes
  out of the environment. The two terminal cases (btop, a project's folder) are written for
  core's rule, not recorded: the old shell ran `$TERMINAL`, core always runs
  `xdg-terminal-exec`, and a folder alone runs the shell the test passes in (`/bin/zsh`).
- `record.jsonl`: the bar's Recording source reading pid and start files written to a temp
  dir, timers replaced by a recorder and the clock frozen; the bar's pill shows the result on a
  stand-in bar. Pid "self" is a live process, "dead" one that has exited. Cases that raised when
  recorded are marked `raises` (core says not recording). It ends with a run: not recording,
  the script says it started, ticks, the recorder dies.
- `setup.jsonl`: the setup sheet driven by random runs of front-door messages, keys (they reach
  the sheet only while it's up), waits (its 1 s clock timer fires while shown) and `fire` (the
  first one-shot timer due hides the sheet, and a hide drops the rest). The old shell also hid a
  sheet that news after its end had brought back; those four steps are corrected by hand.

## launcher.jsonl

- A frozen world: made-up desktop entries in two data dirs, a frecency file, VS Code's storage
  (folder -> workspace.json or None, state.vscdb age in seconds) with fixed modification times,
  timers.json, Hyprland's clients and binds, TZ=Europe/Berlin, LC_ALL=C,
  XDG_CURRENT_DESKTOP=Hyprland, HOME=/usr (projects under /usr show as "~/…"), and the clock
  frozen at `NOW` (2026-11-18, a Wednesday). `goldens.rs` rebuilds it from the file's first
  lines.
- Gio leaves out an entry whose Exec program isn't installed, so the entries' programs are stubs
  in the world's own bin (the first golden line lists them; the Rust test makes the same).
- The `when` cases run at several "now"s in Berlin, including both sides of the 2026 spring gap
  and fall back, and new year's eve.
- Then the whole pipeline: the calculator, time reading and its texts, timers, extras, look-ups,
  scoring, the Things matched over fake bar states (`away` is Bluetooth off with devices
  paired, Wi-Fi joining, no player, no backlight), and the full results with every row recorded
  and ties compared in full. One profile per group, so VPN place rows stay as they are.
- `act` cases: every side effect is replaced by a recorder that writes down the core command
  doing the same thing; that translation is in `daemon/src/modules/launcher/CONTEXT.md`
  ("What Enter does"). The Bluetooth recorder answers Powered as done, so what waits for it
  goes on, and fails Connect, to record what a failure says.

## launcher_act.jsonl

What Enter does on the rows that aren't Things, with the launch, copy, Hyprland eval and timer
start replaced by recorders that write down the core command doing the same (the table in
launcher/CONTEXT.md, "The other rows' Enter"): extras' web, `:sh`, colour and symbol rows,
calc's copy, shortcuts' bindings (made-up binds), a new timer's row. Then the timers' own work
with its subprocess, os and clock replaced: the systemd-run words up to `--` (its
`--setenv=PYTHONPATH` was the old ExecStart, which core changes, so the test leaves it out), the
ring's notification (kind, title, body: on time, late, a timer or not) and the entry added.
SHELL is fixed in the first line; the test swaps it for the one it runs with. TZ=Europe/Berlin,
the clock frozen.

## calendar.jsonl

`calendar.jsonl` and `calendar/*.ics`.

The event expansion run for real (icalendar, x_wr_timezone, recurring_ical_events) on made-up
calendars that use every feature the expansion has (repeats of each kind, EXDATE, RDATE and
periods, moved, cancelled and THISANDFUTURE instances, SEQUENCE, time zones and their DST gaps
and folds, floating times, X-WR-TIMEZONE, declined invitations, meeting links, escapes, folded
lines), for several "today"s and two local zones. Also: the configured calendars over config
texts, where a calendar is, and the cache file name.

## bar.jsonl, net.jsonl

- `bar.jsonl` hand-picked cases: a laptop, a second monitor taking the persistent
  workspaces, a special workspace, one without an id, an active one above 10, none at all.
- `net.jsonl`: Wi-Fi cases include a saved network out of range and a network on another
  device (not listed); a later case has the same networks with the levels moving (the list
  keeps its order) or one more heard. A case with no manager is iwd not running. Bluetooth:
  two found devices swap places by signal while the list keeps its order until the set
  changes (a third one comes).

## How they were cut

The recordings were cut down once, after the old shell was gone (nothing can record them
again):

- Every line is compact JSON (no spaces outside strings). Where each line is checked on its
  own (launcher, clipboard, emoji, inbox_look, bar, notify, inbox, calendar), a line
  that repeats an earlier one exactly is dropped.
- The random runs of audio, dictate, emoji_place (`place`), inbox_chats, inbox_status,
  inbox_thread, media (the players' runs), power (the scenarios), power_daemon, setup, swipe and
  vpn keep only the cases that together reach every code region at every hit-count bucket (1,
  2, 3, 4-7, 8-15, 16-31, 32-127, more) the whole recording reached, and every input and output
  shape (each field's type, emptiness and sign), measured per case with `-C
  instrument-coverage` over all of `daemon/src`. Then mutants of the module's code (comparisons,
  min/max, rounding, `&&`/`||`, `+`/`-`, `==`/`!=`, booleans) were run against the whole
  recording and the cut one, and for each mutant only the whole one caught, the smallest case
  that catches it was put back.
- Hand-picked cases (vpn's first 11, swipe's first 8, media's scripted run, dictate's negative
  runs), the grids and every case that isn't part of a random run were kept whole.
- The tests' case counts are the counts after the cut.
