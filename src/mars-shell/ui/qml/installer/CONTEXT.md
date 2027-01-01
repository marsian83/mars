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
- `--data` defaults to `/usr/share/mars`, where the packages put Mars's data. The window reads
  only `welcome/` there (the planet textures the Welcome uses); the themes and their wallpapers
  come from the engine's catalog.
- `--reduced-motion` turns `Motion.reduced` on: pages switch without sliding, the planet stands
  still. Nothing else sets it here, since the live session has no settings yet.
- It runs under sway (`src/mars-iso/live/layer/usr/lib/mars-live/sway.conf`) as one xdg
  toplevel that sway makes fullscreen; no layer shell, no blur. On a software renderer
  (llvmpipe, softpipe, swrast, or Qt's software backend) `Host.softwareRendering` turns on and the
  planet stops turning; nothing else depends on the GPU.

## The screens

One card, the Welcome's size and look, with the Welcome's step footer: dots in the middle (they
shrink to fit when there are many), Back beside Continue on the right, and on the first screen
the language button on the left. Pages slide as the Welcome's do. Each page is built only while
it is on screen and keeps nothing itself: answers live in `InstallerFlow`. No page scrolls at
1280x720 or larger: lists show at most six rows (`installerPickShown`) and searches narrow them;
the disk options and the Look grid, whose length the machine decides, scroll inside the room
left in the page (`InstallStep.bodyHeight`).

**Where the window is comes from the engine, never from flags of its own** (`InstallerFlow`):
`place()` puts it from the state's `phase`, `needs`, `finish_pressed` and `repair` (survey phases:
hello, or disk once the language is valid; after confirm: the first step whose answer the engine
still `needs`, else review, or finish once Install was pressed; done and failed: finish). It runs
when the window first holds control with a state, after a reconnect or a take over, and when a
failure clears (after Retry), and when a Cancel after Confirm takes the engine back before it.
`place()` first fills every form from the state's `answer_values` (the non-secret values the
engine recorded), so a reconnect, a take over or a new window shows what the engine holds.
Later moves follow the phase (unfinished, repairing, failed, done). A reply naming
`answers_missing` goes to the first of them.

**Every way forward or across sends the page's answer first** (Continue, a dot, a review line):
`InstallerAnswers` builds the page's answers from the window's values and sends them when they
differ from the engine's `answer_values`, or the engine doesn't hold them as valid; a refusal
keeps the page and shows its words (`flow.problems[step]`). **Back never sends**: on every page, repair ones included, it refills the page it leaves
from `answer_values` (a value the engine never recorded keeps what was typed) and clears that
page's secrets, so its unsent edits are dropped. `InstallerFlow` sends every request, keyed by
step, and the replies land there, never on a page (a page may be gone by then). While a request
is out or the state's `busy` is set, Continue, Back and the dots do nothing. Passwords and
passphrases are emptied once accepted, and on done or failed. The account is kept without its
password only while its names equal the engine's `answer_values.user`; changing them needs the
password typed again (a changed computer name alone is sent by itself). "Use my password" sends
`disk_passphrase_same_as_login`, so the engine copies the login password itself.

**Cancel after Confirm**: while the state's `can_cancel` holds after Confirm (the questions and
the wait on finish), the footer offers "Cancel the install", asked once more in a menu.
A `busy` of `save_log` or `try_mars` shows a toast while it runs (`InstallerWords.busy`); a
second request meanwhile is refused `busy` by the engine.

**Away**: a refused hello (`proto_mismatch`: its words, and the window stops connecting), a lost
connection (a spinner until the engine is back; the engine's data is dropped and the window is
placed again), and another window holding control. Refused and lost offer two ways out that
need no engine: "Use the text installer" quits the window (the session's clean exit starts the
text installer on tty2) and Power off asks logind (`Host.powerOff`) ("Installing in another window", with Take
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
| wifi | iwd lists a Wi-Fi device | `answer wifi{copy_profile}` |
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
  Finish ends in phase `done`, so it goes to finish ("Mars is ready"). After a shrink alone
  (`shrunk_only`, `shrink_interrupted`) Leave forgets the record, so its words say it isn't
  asked again. A record the engine can't read comes as stage `unreadable_record` with no disk
  model, offering `forget`.
- **disk** lists the scan's disks (a picker button when there are several; a disk with no room
  can still be picked, so its reasons show). For the chosen disk: one choice per `beside` option
  (shrink a partition, or free space), then "Erase the whole disk". A refused option stays in the
  list, dimmed, with the refusal's words as its line. A shrink shows a size control (arrows and
  drag in 8 GB steps, Page Up/Down 64 GB, Home/End), bounded by the option's keep bounds, or by a
  `state.shrink_checks` result (keyed `disk/partition`) when the option needs a check first. The encryption switch is on by
  default and goes with the plan. The bar shows the disk as it will be.
- **confirm** is built from the `plan` message alone, never the disk page's choices: the title
  and button follow the plan (no `beside` erases, `beside.shrink` shrinks, else free space), the
  sizes are the plan's root partition and `beside.shrink.new_size_bytes`, the typed word is the
  plan's (`ERASE` or `SHRINK`), what is lost shows in the danger colour, and the BitLocker tick shows
  when the plan carries `bitlocker_ack`. The word field has focus, starts empty, refuses paste
  (the paste keys, and any edit that adds more than one character at once), and says "Type it
  in capitals" for a lowercase match. Continue stays off until the word is exact and the tick is
  in. After the engine accepts, Back and the dots no longer reach disk or confirm. While the
  engine's `critical` flag is on (a shrink), a toast asks to keep the charger in.
- **keyboard** and **zone** are a search field over six suggestions. Keyboard suggestions start
  from the language's layout; zone suggestions from the zone the live system already has (unless
  it is UTC), then the language's zone, then the same country, then the same UTC offset. A zone
  search ranks countries, then codes, states and cities, each with most people first. Typing never
  picks: with the picked one out of the list, Enter in the field picks the top match and a second
  Enter continues. Down moves from the field into the list; moving in the list picks.
- **The live layout follows an explicit pick.** When a keyboard is picked (on this step, or
  through the language on hello), `LiveKeyboard.use` switches sway's layout with
  `swaymsg input type:keyboard xkb_layout X` (variant cleared first, then set), so the typed
  word on confirm, the password and the passphrase come out as the keys say. Switches run one
  at a time; the last one asked wins.
- A keyboard whose catalog `console_keymap` is empty, or `us` for a non-US layout, starts as US
  (`startsAsUs`), and the keyboard and passphrase steps say the passphrase is typed with a US
  keyboard at start-up: the disk passphrase prompt only has the console keymap.
- **passphrase**: "Use my password" is on by default and sends `disk_passphrase_same_as_login`;
  it is measured with `check_passphrase{same_as_login: true}` each time the page opens and
  again once the account is accepted, the engine scoring the password it holds, and Continue
  waits for that measure. A login password the start screen can't type (the measure's
  `untypable`, or the engine's `untypable` problem on the held answer) can't be used: the page
  says to choose a passphrase of its own. A passphrase of its own is measured with `check_passphrase` (debounced); the meter
  shows the reply's score, and whether it is weak (same as the login included) is the reply's
  `weak`. A weak or untypable passphrase needs a second Continue ("Use it anyway"), with a line
  for each condition that applies, and is then sent with `accept_weak` and `accept_untypable`,
  each only for the condition that was shown (the login password has only `accept_weak`).
- **recovery** waits for the `recovery_key` message (a spinner until then), shows the key in two
  lines and as a QR code, and needs "I saved this key" ticked while `needs` holds
  `recovery_key_saved`. The key is forgotten once the engine accepts that it was saved; the page
  then says so.
- **wifi** scans only while the page is open (again 10 s after each scan ends). Picking a secured
  network opens its password field under it; Enter joins, Stop cancels a join, and the field
  empties when the join ends. A failure shows under the list: an open network has no field to show
  it beside. A join gives up after 40 s. The answer says only whether to copy the network the
  machine is on; the engine reads which one itself (`wifi_ssid`).
- **copilot** listens for the key itself: evdev code 193 (`KEY_F23`, the key's last code) read
  from the event's scan code, never Qt's key, because xkeyboard-config maps F23 to
  `XF86TouchpadOff`. The record is the modifiers that arrived within `installerCopilotBurstMs`
  before it plus the trigger, the largest gap between them, and whether the key was held past
  `installerCopilotHoldMs`. The default is Dictation when `Host.dictationFits` (7 GiB of memory
  and AVX2), Right Ctrl otherwise, and the page says why.
- **look** lists the catalog's themes as scheme cards; arrows move and pick.
- **review** is built from the state's `answer_values` and `answers` (a refused answer shows its
  problem, a missing one says so) and the disk line from the plan, never from the forms; a line
  goes back to its step, except the disk. The Copilot line names what the key does (`answer_values.copilot`:
  skipped, Dictation or Right Ctrl): that is all the engine records.
- **finish** shows, in this order of priority: the failure (`state.failure`), "Mars is ready"
  (phase `done`; the passphrase line follows the plan's `encrypt`), otherwise "Setting up Mars…"
  with a spinner, shown only after 300 ms. No percentage, and no word about copying except on the
  failure screen, whose title names copying only when the failed step is `write_image`; its line
  names the error, the step, the failed check and the disk effect. Every failure action has a
  control: Continue is Retry, else Cancel, else Power off; the others are footer buttons. A
  failure with `detail.tool` shows a "What stopped" row (the tool and its exit code) and the last
  `installerErrorLinesShown` lines of `stderr_tail`, since the step name alone told the person
  nothing they could pass on.
- "Show the log" is offered on every failure, not Save the log: a person whose install failed
  rarely has a second USB stick at hand. It asks `log_report` and shows the redacted log beside
  a QR code of the report link (`getmars.dev/r#1.…`, decoded by the page in the browser, so the
  report reaches no server until the person sends it). The engine keeps the link under 600 bytes,
  which is a version 20 code at level M: `installerReportQrSize` gives each module 3 px; at 2 px a
  phone misses it off a screen. Save the log (only the engine's `log_targets`) moves into that
  view, and Done goes back to the failure. A failed repair task offers the same view
  (`InstallLogView`), since the engine's report names a repair task's failure too.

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
  date in the live system's zone and the kernel; "Restart when it's set up" sends `when: now`
  and the engine restarts the machine itself once the task is done (the page says it is
  restarting). Other finished tasks offer Restart.
- Open a terminal asks the engine, which runs a root shell in the unlocked Mars on a free VT and
  switches to it; while `repair.terminal.open`, the actions page says "A terminal is open on
  screen N. Type exit there to come back." and offers "Close the terminal" (`close_terminal`).
  A close that left something behind shows the `terminal.failed` failure's line.
- The engine refuses `rescan` while repairing, so a USB stick plugged in after Repair started
  isn't offered for the log until Repair is left.

Keys everywhere: Tab moves through the page, then Back and Continue. Enter continues (when
Continue is on), Escape goes back. Every control has an accessible name and role.

## Where the data comes from

`Catalog` turns the engine's `catalog` fact (the lists the engine checks answers against) into
rows: keyboards with an id, `startsAsUs` and the layout as a short name; zones with their city,
the country's name (from `country_code`, through Qt), the names a search finds them by and the UTC offset now; the locales. The
language menu offers only the languages of `InstallerWords.languages` found there. Themes are
the catalog's `themes` as the engine read them (id, name, dark, colours, wallpaper path), the
same list it checks the theme answer against; until the catalog arrives the window keeps the
colours `Look` seeded.

`LiveKeyboard.copilotDevice` names the keyboard the Copilot key record points at, as Hyprland
names devices (the kernel's name, lowercase, spaces as dashes). Qt on Wayland does not say which
keyboard a key came from, so it picks from `/sys/class/input`: a device that can send
`KEY_F23`, built in (not USB or Bluetooth) before external, falling back to a device with
letter keys.

**Wi-Fi goes through iwd on the system bus** (the live image has no other network manager;
`mars-live` is in iwd's `network` group). The window mirrors iwd's objects (GetManagedObjects,
then InterfacesAdded/Removed and PropertiesChanged) and follows iwd's name, so iwd starting late
or restarting is picked up, and the password agent is registered again each time. iwd asks the
agent of whoever called Connect: the window serves `net.connman.iwd.Agent` at
`/com/marslinux/installer/wifi_agent`, answers RequestPassphrase only for the network being joined
with the password given to `join`, once, and refuses everything else with `Canceled`. The list
holds only open and psk networks (8021x needs settings this page can't take, and iwd can't join
WEP), with bars from GetOrderedNetworks' signal (100ths of a dBm) on the floors core's wifi module
uses. A join that runs out of time or is stopped calls Station.Disconnect, since iwd keeps
trying otherwise. A Wi-Fi device found powered off is switched on while the page is open.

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

Everything from the engine is dropped when the connection goes. The raw line buffers, read and
written, are zeroed once parsed or handed to the socket; the parsed copies a secret passes
through (JSON, `QVariant`, QML strings) are shared and out of reach. A lost connection fails
every waiting request with `refused{code: "disconnected"}`.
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
- `InstallerRepairFlow.qml`: the repair's picked Mars, ordering a task, Restart after a task.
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
  seeds the theme and corners topics), `installerhost` (`Host`: software
  rendering, whether Dictation fits), `catalog` (`Catalog`), `livekeyboard` (`LiveKeyboard`:
  sway's layout, the Copilot key's device),  `wifi` (`InstallerWifi`), `zoneclock` (`Zones`: time, day and
  UTC offset in a zone), `qrmatrix` (`QrMatrix`: QR modules from libqrencode, in-process, so the
  key never reaches a command line).

The text installer has no Copilot step: a VT can't read the key's scan codes in the way the
record needs, so the GUI is the only front end that asks.
