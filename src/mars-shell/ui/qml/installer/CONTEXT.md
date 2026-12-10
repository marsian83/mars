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

| Step | Shown when | Continue does |
|---|---|---|
| unfinished | the engine's phase is `unfinished` (it found an earlier install) | sends `unfinished{action}` |
| hello | first otherwise | sends `answer language`, goes to disk; needs the engine connected. "Try Mars first" quits |
| disk | always | sends `plan`; a refused plan shows its reason under the choices |
| confirm | after a plan | sends `confirm` with the typed word and the BitLocker tick; then the disk steps lock |
| keyboard | after confirm | sends `answer keyboard` |
| account | | sends `answer user`, then `answer hostname` (`<account name>-mars`) |
| passphrase | encryption on | sends `answer disk_passphrase` |
| recovery | encryption on | sends `recovery_key_saved` once |
| wifi | | sends `answer wifi{copy_profile}`; Skip when not connected |
| zone | | sends `answer timezone` |
| copilot | | sends `answer copilot_key` (null when skipped) |
| look | | sends `answer theme`; the whole window recolours as soon as a look is picked |
| review | | sends `finish` |
| finish | after finish, when the install fails, or after an unfinished install was finished | Restart, or Retry |
| repair | the engine's phase is `repairing` (from "Repair Mars" on hello or unfinished) | opens the picked Mars: unlock, or `repair unlock` without a secret |
| repairUnlock | the picked Mars is encrypted | sends `repair unlock{disk, secret}` |
| repairActions | a Mars is unlocked | Fix start-up and Reinstall order a task; Undo and Reinstall go to their page first; Open a terminal; Save the log. Leave sends `repair leave` |
| repairUndo | | sends `repair undo_to_snapshot{snapshot, when}` |
| repairReinstall | | sends `repair reinstall_keep_files` |
| repairTask | a task was ordered, or one is in the state | Restart once done |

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
  `shrink_check` result when the option needs a check first. The encryption switch is on by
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
  it is UTC), then the language's zone, then the same country, then the same UTC offset. Typing
  picks the first match when the picked one falls out of the list. Down moves from the field
  into the list; moving in the list picks; Enter continues.
- **The live layout follows the keyboard answer.** Whenever the picked keyboard changes (on this
  step, or through the language on hello), `LiveKeyboard.use` switches sway's layout with
  `swaymsg input type:keyboard xkb_layout X` (variant cleared first, then set), so the typed
  word on confirm, the password and the passphrase come out as the keys say. Switches run one
  at a time; the last one asked wins.
- A keyboard whose XKB layout has no console keymap in `kbd-model-map` gets `us` as its keymap
  (`startsAsUs`), and the keyboard and passphrase steps say the passphrase is typed with a US
  keyboard at start-up: the disk passphrase prompt only has the console keymap.
- **passphrase**: "Use my password" is on by default. Every edit is measured with
  `check_passphrase` (debounced); the meter shows the reply's score. A weak or untypable
  passphrase needs a second Continue ("Use it anyway") and is then sent with `accept_weak` /
  `accept_untypable`. With "Use my password", the engine's `same_as_login` makes every such
  passphrase weak, so a score above 2 is sent with `accept_weak` without asking.
- **recovery** waits for the `recovery_key` message (a spinner until then), shows the key in two
  lines and as a QR code, and needs "I saved this key" ticked. The key stays in memory until the
  install is done, so Back can show it again.
- **wifi** lists networks only while the page is open (every 10 s). Picking a secured network
  opens its password field under it; Enter joins.
- **copilot** listens for the key itself: evdev code 193 (`KEY_F23`, the key's last code) read
  from the event's scan code, never Qt's key, because xkeyboard-config maps F23 to
  `XF86TouchpadOff`. The record is the modifiers that arrived within `installerCopilotBurstMs`
  before it plus the trigger, the largest gap between them, and whether the key was held past
  `installerCopilotHoldMs`. The default is Dictation when `Host.dictationFits` (7 GiB of memory
  and AVX2), Right Ctrl otherwise, and the page says why.
- **look** lists the themes in `--data`/themes as scheme cards; arrows move and pick.
- **review** lists the answers; a line jumps back to its step, except the disk line, which is
  locked.
- **finish** shows, in this order of priority: the failure (phase `failed`, or an `error` after
  confirm), "Mars is ready" (phase `done`), otherwise "Setting up Mars…" with a spinner, shown
  only after 300 ms so an install that is already done goes straight to ready. No percentage,
  and no word about copying except on the failure screen, whose title names copying only when
  the failed step is `write_image`; its line names the step and the disk effect, and the safe
  changes (`changed_safely`) are listed. Save the log offers the FAT, exFAT or ext4 partitions
  on USB disks.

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
- Open a terminal runs `repair.terminal.argv` in `foot` (in the image as the rescue terminal,
  drawn on the CPU), through `RepairTerminal`; sway's rule makes it full screen over the
  installer, and the installer shows again when it closes. The window runs as `mars-live`, so
  the command must be one that user may run: `nsenter` into the engine's namespace needs root,
  which the engine has to provide.
- The engine refuses `rescan` while repairing, so a USB stick plugged in after Repair started
  isn't offered for the log until Repair is left.

Keys everywhere: Tab moves through the page, then Back and Continue. Enter continues (when
Continue is on), Escape goes back. Every control has an accessible name and role.

## Where the data comes from

`Catalog` reads everything at start, on its own thread, and the lists arrive together
(`Catalog.listed`):

- keyboards: xkb's `/usr/share/X11/xkb/rules/base.xml` (every layout and variant), each paired
  with its console keymap from systemd's `/usr/share/systemd/kbd-model-map` (layout+variant
  first, then the layout alone, then `us`);
- zones: Qt's time zone list (the system's tzdata), only the `Area/City` ones plus UTC, with the
  country and the UTC offset now;
- locales: the UTF-8 lines of `/usr/share/i18n/SUPPORTED`, the list the engine checks a language
  against. The language menu offers only the languages of `InstallerWords.languages` found there.
- themes: `--data`/themes, read at once on first use, since the window's colours need them on
  its first frame.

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
backoff, sends `hello{proto: 1, role: "gui"}` and `take_control`, and keeps:

| Message in | Kept as |
|---|---|
| `state` | `Engine.state` (replaced) |
| `state_patch` | merged into `Engine.state` (RFC 7396) |
| `scan` | `Engine.machine` |
| `plan` | `Engine.plan` (`plan_id`, `plan`, `bitlocker_ack`) |
| `shrink_check` | `Engine.shrinkCheck` |
| `passphrase_strength` | `Engine.strength` (matched to the request by `id`) |
| `recovery_key` | `Engine.recoveryKey` |
| `error` | `Engine.failure` |
| `unfinished` | `Engine.unfinished` |
| `control` | `Engine.inControl` |
| `reply` | resolves the request's callback: ok unless it carries `refused` |

Read from the state: `phase`, `critical`. Requests sent: `plan`, `check_shrink`, `confirm`,
`check_passphrase`, `answer` (language, keyboard, user, hostname, disk_passphrase, wifi,
timezone, copilot_key, theme), `recovery_key_saved`, `finish`, `retry`, `unfinished`,
`restart`, `save_log`, `rescan`, `repair`. Not sent yet: `cancel`, `power_off`, and
`secure_boot_after_first_start`. A lost connection fails every waiting request with
`refused{code: "disconnected"}`.

## Words

Every word on screen is in two singletons. `InstallerWords.qml` holds the pages' words: the
language list (locale, name, greeting, default keyboard and zone), each page's lines,
unfinished installs (`unfinished`: stages and actions), passphrase feedback (`feedback`) and
Wi-Fi failures. `InstallerCodeWords.qml` holds the words for the engine's codes, one map per
code family: disk refusals (`refusals`), request refusals (`refused`), answer problems
(`problems`), what is still needed (`needs`), step errors (`errors`), the step a failure
stopped in (`steps`), disk effects (`effects`), safe changes (`changes`) and partition contents
(`contents`), undo points (`undoPoints`) and repair tasks (`jobs`). A new engine code needs its words there; an unknown code falls back to a general
line.

## Files

- `InstallerApp.qml`: the window, wallpaper, card, toast and menu; the window-wide keys.
- `InstallerFlow.qml`: the answers, the step list, moving between steps, and the Copilot key
  record.
- `InstallerCard.qml`, `InstallStepSlot.qml`, `InstallStep.qml`: the card, a lazily built page, a page's
  title, line and footer state.
- `*Page.qml`: one per step.
- `InstallChoiceLine.qml`, `InstallOptionList.qml`, `InstallSearchPick.qml`, `InstallField.qml`, `InstallSwitchLine.qml`,
  `InstallDiskSize.qml`: the installer's lists, fields and controls, built from `qml/design`.
- `InstallRepair*.qml`: the repair steps. `InstallerFlow` holds what they share: the picked
  Mars, ordering a task, the restart after an undo, the terminal, and saving the log (also
  used by finish).
- `qml/design/parts/installer/StrengthMeter.qml`: the passphrase meter: four bars and a word;
  the first bar lights even at score 0, so "very weak" never reads as "not measured".
- `src/installer/`: `main.cpp` (flags), `engineclient` (`Engine`), `installerlook` (`Look`:
  seeds the theme and corners topics), `installerhost` (`Host`: reduced motion, software
  rendering, whether Dictation fits), `catalog` (`Catalog`), `livekeyboard` (`LiveKeyboard`:
  sway's layout, the Copilot key's device), `repairterminal` (`RepairTerminal`: the repair
  terminal), `wifi` (`Wifi`), `zoneclock` (`Zones`: time, day and
  UTC offset in a zone), `qrmatrix` (`QrMatrix`: QR modules from libqrencode, in-process, so the
  key never reaches a command line).
