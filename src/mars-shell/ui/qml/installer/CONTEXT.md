# Installer front end

`mars-ui installer` is the graphical installer: a fullscreen window in the live session that asks
the questions and drives `mars-installd` over its socket. It is a mode of the `mars-ui` binary
(`src/installer/`, this folder and `qml/design`), so the medium carries one Qt program, not
two. In that mode it never starts mars-core:
its look (colours, corners) is seeded in-process, so it runs before any user session exists.

## Running it

```
mars-ui installer [--socket PATH] [--data DIR] [--reduced-motion]
```

- `--socket` defaults to `/run/mars-install/engine.sock`. Point it at `mars-installd --fixture`
  to try every screen without a disk.
- `--data` defaults to `/usr/share/mars/installer`. It holds `themes/*.toml` (the same files as
  `theme/schemes`), `wallpapers/<theme>.{jpg,webp,png}` (each theme's recoloured wallpaper) and
  `welcome/` (the planet textures the Welcome uses).
- `--reduced-motion` sets `Tokens.reducedMotion`: pages switch without sliding, the planet stands
  still. Nothing else sets it, since the live session has no settings yet.
- It runs under sway (`src/mars-iso/live/layer/usr/lib/mars-live/sway.conf`) as one xdg
  toplevel that sway makes fullscreen; no layer shell, no blur. On a software renderer
  (llvmpipe, softpipe, swrast, or Qt's software backend) `Host.softwareRendering` turns on and the
  planet stops turning; nothing else depends on the GPU.

## The screens

One card, the Welcome's size and look, with the Welcome's step footer: dots in the middle (they
shrink to fit when there are many), Back beside Continue on the right, and on the first screen
the language button on the left. Pages slide as the Welcome's do. Each page is built only while
it is on screen and keeps nothing itself: answers live in `InstallerFlow`. No page scrolls at
1280x720 or larger: lists show at most six rows (`installerPickShown`) and searches narrow them.

**Where the window is comes from the engine, never from flags of its own** (`InstallerFlow`):
`place()` puts it from the state's `phase`, `needs`, `finish_pressed` and `repair` (survey phases:
hello, or disk once the language is valid; after confirm: the first step whose answer the engine
still `needs`, else review, or finish once Install was pressed; done and failed: finish). It runs
when the window first holds control with a state, after a reconnect or a take over, and when a
failure clears (after Retry). Later moves follow the phase (unfinished, repairing, failed,
done). A reply naming `answers_missing` goes to the first of them.

**Every way out of a page sends its answer first** (Continue, Back, a dot, a review line):
`InstallerAnswers` builds the page's answers from the window's values and sends them when they
differ from what was last accepted, or the engine doesn't hold them as valid; a refusal keeps the
page and shows its words (`flow.problems[step]`). `InstallerFlow` sends every request, keyed by
step, and the replies land there, never on a page (a page may be gone by then). While a request
is out or the state's `busy` is set, Continue, Back and the dots do nothing. Passwords and
passphrases are emptied once accepted, and on done or failed; changing the account after that
needs the password typed again. "Use my password" sends `disk_passphrase_same_as_login`, so the
engine copies the login password itself.

**Away**: a refused hello (`proto_mismatch`: its words, and the window stops connecting), a lost
connection (a spinner until the engine is back; the engine's data is dropped and the window is
placed again), and another window holding control ("Installing in another window", with Take
over sending `take_control`). The window never sends `take_control` on its own: the engine gives
control to the first window on `hello`.

| Step | Shown when | Continue does |
|---|---|---|
| unfinished | the engine's phase is `unfinished` | sends `unfinished{action}` |
| hello | first otherwise | `answer language`. Links: "Try Mars first" (`try_mars`), "Repair Mars" |
| disk | always | sends `plan` |
| confirm | after a plan | sends `confirm` with the typed word and the BitLocker tick |
| keyboard | after confirm | `answer keyboard` |
| account | | `answer user`, then `answer hostname` (from the engine's `suggest_names`) |
| passphrase | the plan encrypts | `answer disk_passphrase`, or `disk_passphrase_same_as_login` |
| recovery | the plan encrypts | `recovery_key_saved` while `needs` holds it |
| wifi | the machine has a Wi-Fi device (`/sys/class/ieee80211`) | `answer wifi{copy_profile}` |
| zone | | `answer timezone` |
| copilot | | `answer copilot_key` (null when skipped) |
| look | there are themes | `answer theme` |
| review | | sends `finish` |
| finish | after finish, when the install fails, or after an unfinished install was finished | Restart, or the failure's first action |
| repair steps | the engine's phase is `repairing` | see Repair below |

What decides each screen:

- **unfinished** is built from the `unfinished` message: the disk's model, a line for its
  `stage`, and one choice per offered action. Remove asks twice (its Continue turns into "Remove
  them"). Leave and Install again take the engine back to scanning, so the flow goes to hello;
  Finish ends in phase `done`, so it goes to finish ("Mars is ready").
- **disk** lists the scan's disks (a picker button when there are several; a disk with no room
  can still be picked, so its reasons show). For the chosen disk: one choice per `beside` option
  (shrink a partition, or free space), then "Erase the whole disk". A refused option stays in the
  list, dimmed, with the refusal's words as its line. A shrink shows a size control (arrows and
  drag in 8 GB steps, Page Up/Down 64 GB, Home/End), bounded by the option's keep bounds, or by a
  `state.shrink_checks` result (keyed `disk/partition`) when the option needs a check first. The encryption switch is on by
  default and goes with the plan. The bar shows the disk as it will be.
- **confirm** is built from the `plan` message and the option picked on disk: the title and
  button follow the option (erase, shrink, free space), the typed word comes from the plan
  (`ERASE` or `SHRINK`), what is lost shows in the danger colour, and the BitLocker tick shows
  when the plan carries `bitlocker_ack`. The word field has focus, starts empty, refuses paste
  (the paste keys, and any edit that adds more than one character at once), and says "Type it
  in capitals" for a lowercase match. Continue stays off until the word is exact and the tick is
  in. After the engine accepts, Back and the dots no longer reach disk or confirm. While the
  engine's `critical` flag is on (a shrink), a toast asks to keep the charger in.
- **keyboard** and **zone** are a search field over six suggestions. Keyboard suggestions start
  from the language's layout; zone suggestions from the zone the live system already has (unless
  it is UTC), then the language's zone, then the same country, then the same UTC offset. Typing never picks: with the picked one out of the list, Enter in the field picks the top
  match and a second Enter continues. Down moves from the field into the list; moving in the
  list picks.
- **The live layout follows an explicit pick.** When a keyboard is picked (on this step, or
  through the language on hello), `LiveKeyboard.use` switches sway's layout with
  `swaymsg input type:keyboard xkb_layout X` (variant cleared first, then set), so the typed
  word on confirm, the password and the passphrase come out as the keys say. Switches run one
  at a time; the last one asked wins.
- A keyboard whose catalog `console_keymap` is empty, or `us` for a non-US layout, starts as US
  (`startsAsUs`), and the keyboard and passphrase steps say the passphrase is typed with a US
  keyboard at start-up: the disk passphrase prompt only has the console keymap.
- **passphrase**: "Use my password" is on by default and sends `disk_passphrase_same_as_login`;
  nothing is measured then, since the window no longer holds the password. A passphrase of its
  own is measured with `check_passphrase` (debounced); the meter shows the reply's score, and
  whether it is weak (same as the login included) is the reply's `weak`. A weak or untypable
  passphrase needs a second Continue ("Use it anyway") and is then sent with `accept_weak` and
  `accept_untypable`.
- **recovery** waits for the `recovery_key` message (a spinner until then), shows the key in two
  lines and as a QR code, and needs "I saved this key" ticked while `needs` holds `recovery_key_saved`. The key stays in memory until the
  install is done, so Back can show it again.
- **wifi** lists networks only while the page is open (every 10 s). Picking a secured network
  opens its password field under it; Enter joins, Stop cancels a join, and the field empties
  when the join ends. Every `nmcli` run is killed past its limit.
- **copilot** listens for the key itself: evdev code 193 (`KEY_F23`, the key's last code) read
  from the event's scan code, never Qt's key, because xkeyboard-config maps F23 to
  `XF86TouchpadOff`. The record is the modifiers that arrived within `installerCopilotBurstMs`
  before it plus the trigger, the largest gap between them, and whether the key was held past
  `installerCopilotHoldMs`. The default is Dictation when `Host.dictationFits` (7 GiB of memory
  and AVX2), Right Ctrl otherwise, and the page says why.
- **look** lists the themes in `--data`/themes as scheme cards; arrows move and pick.
- **review** is built from the state's `answers` (a refused answer shows its problem, a missing
  one says so) and the disk line from the plan; a line goes back to its step, except the disk.
- **finish** shows, in this order of priority: the failure (`state.failure`), "Mars is ready"
  (phase `done`; the passphrase line follows the plan's `encrypt`), otherwise "Setting up Mars…"
  with a spinner, shown only after 300 ms. No percentage, and no word about copying except on the
  failure screen, whose title names copying only when the failed step is `write_image`; its line
  names the error, the step, the failed check and the disk effect. Every failure action has a
  control: Continue is Retry, else Cancel, else Power off; the others are footer buttons. Save the
  log offers only the engine's `log_targets`.

**Repair** has its own steps: while the phase is `repairing` (or a repair step is shown) the step
list is the repair one, with no dots. Back follows the repair, not the list: unlock goes to
the list, undo and reinstall to the actions, a finished task to the actions; Back on the list
sends `leave`, and the actions page leaves with its Leave button. When the phase leaves
`repairing` the window jumps to unfinished (if the engine went back there) or hello. A window
that starts mid-repair opens at the task, the actions or the list, by what `repair` holds.
- The list shows the Mars installs found (`repair.found`), a spinner while `looking`.
- Unlock is one password field for the passphrase or the recovery key; `wrong_secret` shows
  under it and the field empties for another try. The secret lives only in the field.
- A hibernated Mars (`unlocked.hibernated`) offers only Save the log, and the line says to
  start Mars and shut it down.
- Undo lists the newest `installerUndoShown` points (`undo_points`, newest first) with their
  date in the live system's zone and the kernel; "Restart when it's set up" sends `when: now`,
  and the window sends `restart` once the task is done.
- Open a terminal asks the engine, which runs a root shell in the unlocked Mars on a free VT and
  switches to it; while `repair.terminal.open`, the actions page says "A terminal is open on
  screen N. Type exit there to come back."
- The engine refuses `rescan` while repairing, so a USB stick plugged in after Repair started
  isn't offered for the log until Repair is left.

Keys everywhere: Tab moves through the page, then Back and Continue. Enter continues (when
Continue is on), Escape goes back. Every control has an accessible name and role.

## Where the data comes from

`Catalog` turns the engine's `catalog` fact (the lists the engine checks answers against) into
rows: keyboards with an id, `startsAsUs` and the layout as a short name; zones with their city,
the country's name (from `country_code`, through Qt) and the UTC offset now; the locales. The
language menu offers only the languages of `InstallerWords.languages` found there. Themes come
from `--data`/themes, read at once on first use, since the window's colours need them on its
first frame.

`LiveKeyboard.copilotDevice` names the keyboard the Copilot key record points at, as Hyprland
names devices (the kernel's name, lowercase, spaces as dashes). Qt on Wayland does not say which
keyboard a key came from, so it picks from `/sys/class/input`: a device that can send
`KEY_F23`, built in (not USB or Bluetooth) before external, falling back to a device with
letter keys.

**Wi-Fi goes through `nmcli`**, not NetworkManager's D-Bus API: joining a network over D-Bus
needs a connection settings map per security type (WPA, SAE, enterprise) or a secret agent of
our own, which `nmcli device wifi connect --ask` already is. The password goes to it on stdin,
never on a command line. `nmcli` is in the live image, and the list runs only while the page is
open.

## The protocol as this window uses it

Wire rules and types in `src/mars-installer/proto`: one compact JSON
object per line, `t` on every message. `Engine` (`src/installer/engineclient.*`) connects with
backoff and sends `hello{proto: 2, role: "gui"}`; a refused hello is kept (`refusedHello`) and
the window stops reconnecting. It keeps:

| Message in | Kept as |
|---|---|
| `state` / `state_patch` | `Engine.state` (replaced / merged, RFC 7396) |
| `control` | `Engine.inControl`, `Engine.elsewhere` |
| `scan` | `Engine.machine` |
| `plan` | `Engine.plan` |
| `catalog` | `Engine.catalog`, read by `Catalog` |
| `log_targets` | `Engine.logTargets` |
| `recovery_key` | `Engine.recoveryKey` |
| `unfinished` | `Engine.unfinished` |
| `passphrase_strength`, `suggested_names` | held by id and given to that request's reply as `data` |
| `reply` | resolves the request's callback: ok unless it carries `refused` |

Everything from the engine is dropped when the connection goes, and each line read is zeroed
once parsed. A lost connection fails every waiting request with `refused{code: "disconnected"}`.
Not sent yet: `secure_boot_after_first_start`.

## Words

Every word on screen is in two singletons. `InstallerWords.qml` holds the pages' words: the
language list (locale, name, greeting, default keyboard and zone), each page's lines,
unfinished installs (`unfinished`: stages and actions), passphrase feedback (`feedback`) and
Wi-Fi failures. `InstallerCodeWords.qml` holds the words for the engine's codes, one map per
code family: disk refusals (`refusals`), request refusals (`refused`), answer problems
(`problems`), what is still needed (`needs`), step errors (`errors`), the step a failure
stopped in (`steps`), disk effects (`effects`), safe changes (`changes`) and partition contents
(`contents`), undo points (`undoPoints`) and repair tasks (`jobs`). A new engine code needs its words there; an unknown code gets a neutral line naming the code, and a
safe change with no words is left out.

## Files

- `InstallerApp.qml`: the window, wallpaper, card, toast and menu; the window-wide keys.
- `InstallerFlow.qml`: the window's values, the step list, placing and moving, and requests.
- `InstallerAnswers.qml`: each step's answers and whether they still need sending.
- `InstallerRepairFlow.qml`: the repair's picked Mars, ordering a task, the restart after an undo.
- `InstallerCopilotKey.qml`: the Copilot key record.
- `InstallerCard.qml`, `InstallStepSlot.qml`, `InstallStep.qml`: the card, a lazily built page, a page's
  title, line and footer state.
- `*Page.qml`: one per step.
- `InstallChoiceLine.qml`, `InstallOptionList.qml`, `InstallSearchPick.qml`, `InstallField.qml`:
  the installer's lists and fields, built from `qml/design`. A refused choice stays pickable,
  dimmed, and its whole reason shows under the list (`parts/installer/ChoiceNote`).
- `InstallAway.qml`: the refused, lost and other-window screens.
- `InstallRepair*.qml`: the repair steps.
- `qml/design/parts/installer/StrengthMeter.qml`: the passphrase meter: four bars and a word;
  the first bar lights even at score 0, so "very weak" never reads as "not measured".
- `src/installer/`: `main.cpp` (flags), `engineclient` (`Engine`), `installerlook` (`Look`:
  seeds the theme and corners topics), `installerhost` (`Host`: reduced motion, software
  rendering, whether Dictation fits), `catalog` (`Catalog`), `livekeyboard` (`LiveKeyboard`:
  sway's layout, the Copilot key's device),  `wifi` (`Wifi`), `zoneclock` (`Zones`: time, day and
  UTC offset in a zone), `qrmatrix` (`QrMatrix`: QR modules from libqrencode, in-process, so the
  key never reaches a command line).

The text installer has no Copilot step: a VT can't read the key's scan codes in the way the
record needs, so the GUI is the only front end that asks.
