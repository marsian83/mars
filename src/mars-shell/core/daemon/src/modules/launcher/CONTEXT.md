# launcher

Facts the code can't show. Goldens in `core/goldens/launcher.jsonl`
(`goldens.rs` rebuilds its frozen world from the file's first lines).

## The typing path

- `launcher.query {gen, text}` is fire-and-forget, latest wins; `launcher.results` is the
  answer. The sources run in this order: calc, apps (a project's
  row stands in for its window's, and so does a Steam game's: `steam/CONTEXT.md`), Steam's
  games, projects, Things, timers, shortcuts, settings rows (modules/settings/CONTEXT.md), extras (the web
  fallback when nothing else matched), then the slow rows; a stable sort by score, so equal
  scores keep that order; the first 8 are shown.
- A query that also reads as a conversion skips the Things: "100 c to f" is not "Connect VPN
  to France".
- Zen's pages (bookmarks and history) are looked up off the loop after every keystroke, its open
  tabs once per open; both join the rows a moment later ("Pages from Zen", "Open tabs in the browsers").
- The slow side (a conversion through qalc, a look-up) is asked 250 ms after typing stops, one
  job at a time; a query asked while qalc runs waits, and only the newest one does. An answer
  for an older generation is dropped. qalc's answers are remembered (64), a failure is not.
- What the sources read is collected again on each open (`ui.shown` gains `launcher`): desktop entries, the frecency file, Hyprland's `clients` and `binds`
  (read-only queries), VS Code's storage, timers.json, the Things, where Zen's profile is,
  Steam's library, the settings index (kept by the settings module, read again only when
  index.json's mtime changes).

## Rows on the wire

- `key` is the row's stable identity: the ui keeps its selection on it across updates.
- An app's icon is a theme name or a path (Gio's `GIcon.to_string()`); a path goes out as
  `lead.path`, a name as `lead.icons`.
- A `Symbol` row's glyph is drawn large in the text font (`lead.symbol`).
- `keep` asks the ui to leave the selection where it is (a slow answer joined, a Thing changed
  while shown, a row was armed).

## Where the Things come from

Every source is another module's topic (`live.rs` `TOPICS`), never a read of the system. Where
a panel's topic says less than the launcher needs, the owning module publishes the launcher's
part too:

- `wifi.networks` rows carry `connected` (iwd's Network.Connected, true while joining as well,
  so "Disconnect from …" is offered). The joined network is `wifi.current`, not a row.
- `bluetooth.paired` (state): Powered of the adapter the panel reads (the first that is on, else
  the first), the one `bluetooth.power` switches, and every Paired device of any adapter by path,
  named Alias or Name or "Device". The panel's lists can't stand in: they are the chosen
  adapter's, Paired or Bonded, and empty while Bluetooth is off, where "Connect AirPods" is
  still offered (switching Bluetooth on first).
- `vpn` has `target` and `target_title` ; `vpn.places` is
  published while `launcher` shows too, and its country rows carry `cc`. A server's key is its
  bare name (`mars-vpn up NAME`), the place row's id is `server/NAME`.
- Sound rows exist with no PipeWire at all ; the sinks offered are
  `audio.sinks` rows that aren't the default (the list holds only offered ones and the default).

## Live while shown (a decision)

A source is rebuilt whenever one of its topics changes while the launcher shows, and the results are published again with `keep`. The alternative (frozen per open) left
a row saying "Turn Wi-Fi Off" after Wi-Fi went off elsewhere; and the VPN places reach the hub a
moment after the launcher opens, which a frozen build would miss.

## What Enter does

Each Thing carries an `Act`: core commands of the module that owns the change. Wi-Fi power is
`wifi.power`, Bluetooth `bluetooth.*`, sound `audio.set`/`audio.default`, brightness
`display.brightness`, night light `display.nightlight {on: not now}`, VPN `vpn.up/down`, power
profiles `power.mode`, the hotspot `hotspot.power`, Do Not Disturb `notify.dnd`, media control
`media.control`, the session verbs `session.*`, a panel's show and `open inbox SERVICE CHAT`
`ui.open`, an Inbox account `ui.open {panel: messages, args: [SERVICE]}`, a call `inbox.call_start
{service, chat}` or `inbox.call_number {number}`, cancelling a timer `launcher.cancel_timer`. Steps run in order, each only after the
one before worked (Bluetooth on, then connect); a failed connect posts "Couldn't connect NAME"
with the error.
A verb not known answers `unknown`/`unavailable` and nothing happens (logged).

A project's Shift+Enter is `spawn.cmd {argv: [], terminal: true, folder: PATH}`: it runs
the chosen terminal in PATH (`xdg-terminal-exec --dir=PATH`, modules/CONTEXT.md "spawn"). A project
without a window opens with `spawn.cmd {argv: [code, PATH], app: true}` (a remote one with
`--folder-uri URI`).

## Apps

An app's Enter is `spawn.app {desktop_id}` (an action's `{desktop_id, action}`); a running app's
Shift+Enter opens another the same way. An entry with `Terminal=true` runs in the chosen terminal
(`spawn.cmd {argv, terminal: true}`) with its Exec line split as GLib's g_shell_parse_argv
splits it (util/shell_words.rs; field codes like `%F` dropped). An Exec line that doesn't split
(an open quote) falls back to `spawn.app`. Each opening counts as a use in
`launcher.json` (20 stamps kept per app, one write at a time).
An action ranks on its words alone: its app's uses don't lift it (Steam's games once put its
"Settings" action over the system's Settings). A window whose title is just its app's name, and
the app's only window, gets no row of its own: the app's Running row already goes to it.
Going to a window (a window's row, a running app's or open project's Enter) is
`hypr.focus_window {address}`; a running app's Enter counts a use, a window's or project's
doesn't.

## The other rows' Enter (goldens: `core/goldens/launcher_act.jsonl`)

- Copy rows (the calculator's plain digits, a colour's hex or Shift+Enter rgb(), a symbol) are
  `clipboard.copy {text}`, which feeds `wl-copy` the text on stdin.
- A calculation's Shift+Enter opens the Calculator app with what was typed (less a leading `=`):
  `spawn.app` with the entry's `open-expression` action and the expression as its `parameter`,
  which reaches the app over the session bus (`ActivateAction`). The goldens' calc rows gained
  that Shift+Enter when the app was added; the old shell had none.
- Web rows are `spawn.open {uri}` (the default browser, as an app), the query URL-quoted with `+` for spaces.
- `:sh CMD` is `spawn.cmd {argv: [$SHELL, -c, CMD], app: true}`; Shift+Enter runs
  `CMD; exec $SHELL` in the chosen terminal. `$SHELL` is core's own (systemd gives user services the
  login shell), else `/bin/sh`.
- A key binding is `hypr.run_binding {keys}` (its first keys); hypr waits the 150 ms.
- A new timer is `launcher.set_timer {kind, label, length, due}`, sent back to the launcher.

## Keeping timers

- `$XDG_STATE_HOME/mars/timers.json` is changed only under an exclusive `flock`, rewritten in place, entries kept as they
  are (fields core doesn't know survive).
- A timer is a transient systemd user timer `mars-timer-ID` (`systemd-run --user --collect
  --on-calendar=LOCAL TIME`, never sooner than 1 s from now, AccuracySec=1s). Its command is
  `mars-core-ctl --dir CORE_DIR call launcher.ring {"id": ID}`, the ctl
  beside core's own binary: a dev core's timers ring into that dev core. One whose core isn't
  running is lost to that core until a core re-arms it.
- The length counts from Enter, not from typing (`set_timer`'s due is used only without one).
- `launcher.ring` marks the entry `ringing`, sounds `alarm-clock-elapsed` (the chosen sound theme's)
  and posts a critical note of Mars's own (`notify.post`, `suppress_sound`, so it doesn't ring twice),
  which shows in every quiet time. A timer or alarm rings over and over (`sounds.ring`, which ends by
  itself after 2 minutes) and has a Stop button; a reminder plays once.
- Once the note is gone (Stop, Snooze, dismissed) notify tells `launcher.ring_closed {key, answer}`,
  refused from any client. The sound stops when no other one is still ringing, Snooze sets a new one
  5 minutes on, and only then the entry leaves the file. An id already gone (cancelled as it came due)
  or already ringing does nothing.
- So a timer is never lost and never rings twice: an entry still marked `ringing` when the module
  starts had no answer (core restarted, the user logged out), and rings again. When `notify` starts
  again (`core.modules`), every ringing one's note is posted again, under its key, without a new sound.
- Its label is what the person typed, so the note has `said_to_others`: "Reminder", "Timer" or "Alarm"
  with its time, and the failed one "Couldn't set a reminder".
- At the module's start a core that may act sets again every pending timer systemd doesn't list
  (a reboot); one past due rings a second later.
- A timer systemd-run refuses is posted as "Couldn't set NAME" and answered `failed`; it stays
  in the file.

## Confirm rows and stale Enters

A confirm row needs two Enters: the first shows `confirm`, the second runs it, and any rebuild
of the rows (a keystroke, a slow answer joining) loses the arm. The first `launcher.activate` of a confirm row arms it (reply `armed`,
results `armed`), the second does it, and new rows (another generation, or rows that differ)
disarm. Results carry `rev`; an activate with `rev` acts on the rows of that publication, so an
Enter that raced a live change does what the row said when the user pressed it.

## The calculator (`calc/`)

Arithmetic is worked out here with CPython's number rules, which the goldens pin. Conversions ("5 km to mi") go to qalc. qalc runs off the loop, a moment after typing stops.

- What counts as a sum: there has to be an operator, a known function call, or a leading `=`.
  A lone number isn't a sum.
- `%` straight after a number is a percent ("15% of 80"; `of` multiplies). `x + y%` means
  x·(1 + y/100). So "-7 % 3" is not a sum (it reads as "-(7/100) 3"), but "(-7) % 3" is 2.
- A power whose exponent is above 10,000, or whose result would pass 1,000,000 bits, is "not
  a sum".
- Every `Raised` (division by zero, overflow, a bad value or type) makes the query not a sum.
- The numbers follow CPython, not IEEE shortcuts:
  - int/int and int→float are correctly rounded (`long_true_divide`, `_PyLong_Frexp`: a 55-bit
    quotient plus a sticky bit, then round half-even to 53 bits).
  - The result is scaled by two powers of two, so a tiny result doesn't underflow on the way.
  - `//` and `%` on floats work as `float_divmod` does them.
  - `**` raises on overflow and on 0 to a negative power.
  - A negative base to a fractional power gives a complex number. Only `abs()` turns one back
    into a real answer; a complex answer is not shown.
  - Bools are ints.
- `round(x, n)` rounds the exact binary value half-even (`float.__round__`). An n above 323
  returns x unchanged. An n below -308 gives ±0. A float n is a TypeError.
- `log` of an int too big for a float goes through frexp (`loghelper`). `ln(x, b)` is
  `math.log(x, b)`. `fact` takes only ints from 0 to 1000.
- The parser accepts only the part of Python's expression grammar the calculator evaluates;
  anything else doesn't parse and is "not a sum".
  - Precedence and associativity are Python's (`-2**2` is -4, `2**3**2` is 512).
  - Limits copied from CPython: 200 nested brackets (its tokenizer) and 900 levels of unary or
    power nesting.
  - Refused: a name character right after a number ("invalid decimal literal"), augmented
    assignment (`**=`, `+=`), imaginary literals, keywords, and leading zeros in a decimal int
    unless every digit is 0. `True` and `False` are numbers.
  - Underscores must sit singly between digits (`0x_1` is allowed).
- How an answer is written (`shown`): grouped digits for display, plain digits to copy.
  - Floats use Python's `.10g`. Rust's `{:e}` rounds the exact value, as CPython's dtoa does,
    so the digits match.
  - A float that is a whole number below 1e15 is shown as an int.
  - An int longer than 30 characters isn't grouped.
  - An int past 13,280 bits (4,000 digits at about 3.32 bits each) is written as mantissa e
    exponent. Python's `str(int)` refuses above 4,300 digits.
- qalc queries:
  - The conversion pattern's greedy `.*` takes the last connector, so "10 in to cm" means
    inches.
  - The target is sent as `to -UNIT`, which makes qalc answer in that unit alone.
  - Temperatures (f, c, k, °f, °c) are spelled out at both ends.
  - Units people type in lowercase that qalc reads differently are fixed: kb→kB, mb→MB, gb→GB,
    tb→TB, kmh/kph→km/h.
  - The core may only ask qalc when it is allowed to act: on a currency's first use, qalc
    fetches exchange rates into the user's files.
- qalc answers are dropped when the line is empty, contains "error", or repeats the question.
  They are also dropped when they contain `×` or `·` and the query didn't: that means qalc
  couldn't turn the units into the ones asked for.

## Times, timers and reminders (`when.rs`, `timers.rs`)

- A query is a timer or a reminder when it holds a length or a time, in any order. The words
  left over become its label, with glue words ("to", "me", "the", …) trimmed from both ends.
- Local time uses jiff in the given zone (`machine_zone` in use, a fixed one in the goldens). The
  arithmetic is done on the naive local time, then the zone is applied.
- Digits are ASCII only, here and in the colour parser. 
- A bare number counts as a time only after "at" or "by", so "brightness 40" stays a number.
  After "timer", a bare number is minutes ("timer 25"). After "alarm", it is the hour the alarm
  rings ("alarm 7", and an alarm's 7 is the morning).
- A length and a time together ("in 10 min at 5") is ambiguous, so it gives nothing.
- An hour without am/pm:
  - 12 in the evening or at night means the midnight that ends that day;
  - before 7 means the afternoon;
  - with a weekday or a later day it means the morning;
  - otherwise it means whichever of the two comes next.
- A part of the day alone gives its hour: morning 9, afternoon 14, evening 18, night 20.
- A due time more than 366 days away gives nothing.
- `timers.rs` reads them, `timer_units.rs` computes the systemd units (golden-tested), and
  `timer_commands.rs` keeps them. See "Keeping timers".
- `Phrasing::Conversion`: when the query also reads as a conversion ("5 m to ft"), it is a length but not
  a timer, unless a timer word was used or the label has two or more words.
- "timers" with none set shows a note row (key `note`: Enter does nothing).

## Smaller sources (`extras.rs`, `lookup.rs`) and matching

- The web rows answer `?query`. A single web row is also the fallback when no other source
  finds anything. `:sh CMD` is a shell row.
- The look-ups (`lookup.rs`) own `:def word`, `:de text` and `:en>fr text`. While
  one of those is typed, the slow side asks the network in place of qalc, on a blocking
  thread through `util/http` (curl). Definitions come from dictionaryapi.dev, which answers about
  one request in three with a 5xx and then a 200, so a server error is asked again up to three
  times. Translations come from Google's free `gtx` client; when it says 429 the same service is
  asked through the `dict-chrome-ex` client, which is rate-limited apart. Answers are kept for
  the last 64 queries; a failure (a note row) is not kept, so it is asked again.
- Symbols come from `symbols.tsv`. Each
  name is stored with a leading space, so " arr" finds the start of a word. Shorter names rank
  first.
- The colour row's HSL comes from the standard RGB-to-HLS conversion.
- Hex made only of letters ("ccc", "add", "decade") is a colour only with its `#`: bare, it is
  a word someone is searching for, and the colour row would outrank the app or project. This
  departs from the recorded goldens, so the bare "abc" golden expects no colour.
- Matching is the `mars-textmatch` crate (`core/textmatch`, its CONTEXT.md has the tiers),
  shared with the Store; `mod.rs` imports it as `text`. Each candidate's `Text` is built once,
  when the index loads, not on every keystroke.
  - Names (apps and their actions, windows, projects, games) pass `Letters::MayScatter`; everything else passes
    `Letters::Adjacent`.
  - Every source passes `Typos::Refused`: launcher results stay what the hands learned.
    Forgiving typos is one argument per source, for the user to decide.

## Apps and windows

- Use counts come from `~/.local/state/mars/launcher.json` (`{"uses": {key: [stamps]}}`), read
  only here: recording a use belongs to activation. One stamp that isn't a
  number (numbers, bools and numeric strings count) drops the whole file; each key
  keeps its last 20 stamps. Frecency is a sum of halvings with a 3-day half-life.
- With nothing typed: the 8 most used keys, the first 5 that are installed apps, as "Frequent".
- Score ties go to the shorter name (`- len(name)/100`: "k" finds kitty before longer names).
- A desktop action ("New Private Window") shows only when a query word matches its label
  ("firefox private").
- A running app's Enter goes to its window, Shift+Enter opens another ("new window").
- Windows are `hyprctl clients`: mapped, with a title, ordered by `focusHistoryID` (missing
  sorts last as 99). A window's app is found by its class (else initialClass), lowercased,
  against StartupWMClass first, then the desktop id without `.desktop`, then that id's last
  dotted part ("org.gnome.Nautilus" -> "nautilus").

## Projects

- Read from VS Code's own `~/.config/Code/User/workspaceStorage/*/workspace.json`: `folder`
  when truthy, else `workspace`; non-strings and `vscode-userdata:` URIs are skipped. Last use
  is the mtime of the folder's `state.vscdb` (else the folder's), the newest among folders
  naming the same URI.
- A local project whose path isn't a directory is dropped. That drops `.code-workspace` files
  too.
- Remote URIs: `ssh-remote+<hex of JSON {hostName, user}>` shows as `user@host`;
  `ssh-remote+alias` as the alias. URIs are split and unquoted (bad `%` escapes kept as they are).
- A VS Code window (classes com.microsoft.vscode, code, code-oss, vscodium) is matched to the
  newest unmatched project whose name equals the title's folder: `… - FOLDER - Visual Studio
  Code`, or `FOLDER [..] · TAB`. That project's row stands in for the window's row.
- "code", "vscode", "vsc", "project(s)" alone list the 5 newest. Recency adds up to 8,
  decaying as e^(-age / 7 days).

## Shortcuts

- From Hyprland's `j/binds` (read-only). Kept: binds with a description, not mouse, release
  or submap ones, and not `switch:` keys. A bind with no key name uses `code:KEYCODE`.
- Keys are named by hypr's `KeyCombo` (`hypr/CONTEXT.md`, "Bindings"), shared with Settings'
  Shortcuts page.
- A description is also matched with each two adjacent words run together ("full screen"
  matches "fullscreen"), and the query is retried stemmed (-ing, -er, -ed, -s, leaving at
  least 3 letters) and joined.
- Without "shortcut(s)/keybind(s)/hotkey(s)/…" in the query: fewer than 3 letters in total find
  nothing (they are an app's first letters), only word-start matches or better show, at most
  3, and binds on labelled keys only (all XF86: Mute, Play) are left out. That asked/unasked
  rule is `asked_source.rs`, shared with settings rows.

## Things

- The number word is ASCII digits only.
- A stated Thing ("Wi-Fi Is Already On") shows only when the query has its verb. With no
  nouns, the verb itself must match the Thing's name ("mute", "pause").
- Both Night Light rows' sub text is display's `stated` ("On until 07:00", "Off until sunset
  (18:02)", "Off"), empty while the daemon isn't running.
- Sources go in this order (wifi, bluetooth, sound, display, vpn, power + hotspot,
  notifications, media, session, inbox, panels, welcome); `live::TOPICS` maps topics to them, and the
  hotspot belongs to the power source. A source that answers None gives no
  rows. "Finish setting up" (welcome) shows only while `welcome`'s stage is `after` with rows
  left.
- Inbox accounts: `inbox.overview`'s lines are the connected accounts, under the names and counts the
  window's switcher shows, and the only views the window can open on. Any other account's row and
  "Connect Telegram" (an app with no account) open the Accounts page. "Connect" is in the title
  shown but not in what is matched: typing "connect" is about networks and devices.
- Calls: a recent chat whose `inbox.recent` row says `calls` (its app calls, not a group) gives
  "Call NAME" beside "Message NAME"; while `inbox.phone.on`, each number of an
  `inbox.phone_people` person gives a "Call NAME" row (sub "LABEL · NUMBER", matched by name and
  digits). Call rows weigh 0.8, below apps for a bare name; "call", "dial" and "ring" are the
  `call` verb and "message" the `message` verb, so "call X" drops the message row and lifts the call.
  These things are `needs_name`: a verb alone ("message", "call") lists none of them.
- A typed number (dial.rs) reads the raw text, since NUMBER takes 1-3 digit words as a level:
  "call/dial/ring NUMBER" (3+ digits, `*`, `#`, `,` and `;` allowed) scores just above the calculator,
  and only while the phone is on. A bare number needs a phone's shape (`parse_bare`): 10-15
  digits, or `+` and 7-15, no `.` and no `*#,;`, so dates, IP addresses, decimals and 1,000,000
  stay sums; it scores just below the calculator. The verb words are things.rs's VERBS (the
  `call` verb), and `util::phone_number` is the one parser for typed text and `tel:` links; Lens
  shares its 10-15 digit length (`has_phone_length`).
- "Activity" (panels.rs) is not in the goldens' world: its Thing runs `settings.open {page: "activity"}`
  through the act runner, and the goldens' world leaves it out (`settings::things` under test).
  "quit <app>" is not offered: the launcher has no verb on a running app besides focusing it.
- Lock and Sleep act at once; the rest end what's running and
  confirm first.
- Volume's level is the sink's volume × 100, rounded half to even.

## Pages from Zen (`places.rs`, `pages.rs`, `page_search.rs`)

- Zen is a Firefox fork: history and bookmarks are its profile's `places.sqlite` (`moz_places`;
  `moz_bookmarks` type 1, `fk` to the place). The profile is the one `profiles.ini`'s
  `[Install…] Default=` names, else the `[Profile…]` with `Default=1` (the latter alone can name
  a profile Zen doesn't use). Folders tried: `$XDG_CONFIG_HOME/zen`, then `~/.zen`. A test core
  reads only `MARS_CORE_ZEN_HOME`, never the user's.
- While Zen runs it holds the database with an exclusive lock: a plain read fails ("database is
  locked"). `immutable=1` reads past the lock but ignores the WAL, which held an hour of visits
  when measured. So core reads a copy, `places.sqlite` and its `-wal` in
  `$XDG_CACHE_HOME/mars/launcher/zen/`, each copied only when its size or mtime differs from the
  copy's (a copy carries its source's mtime). The main file changes only at Zen's checkpoints, so
  an open usually copies just the WAL (a few MB). A main file that changed during the copy (a
  checkpoint) gives no pages until the next open; any failure does the same, logged once.
- Nothing is held while the launcher is closed. The copy is refreshed and opened (read-only,
  SQLite page cache 256 KiB) at the first lookup of an open, kept while it shows, dropped on
  hide. One lookup at a time; the newest waiting one goes next.
- A lookup scans `moz_places` (`NOT INDEXED`): walking the frecency index costs one row lookup
  per page and took ~80 ms when few pages matched; the scan takes ~15 ms whatever is typed.
  Every word must be in the title or URL (`LIKE`: ASCII letters only fold case), http(s) only,
  not hidden, frecency above 0, history last visited in the past 30 days (a decision; bookmarks
  have no age limit); bookmarks and history are asked apart, each the 24 highest in
  frecency. A bookmarked URL is a bookmark, not history. The rows are then scored here with `text.rs` on the title, the
  site and the address.
- Asked from 3 letters (the shortcuts' unasked minimum), not for `?`, `:sh`, look-ups or
  conversions. The rows go out at once with the last lookup's pages filtered by the new words,
  then again with the fresh ones (`keep`, unless the first row changed): typing never blinks the
  page rows away and back.
- Where they rank (a decision): at most 3, below every other source. A bookmark whose title or
  site has every typed word at a word start scores 30 (the weakest app, window or project match
  is above 31), so it is above the web fallback (1): typing a bookmark's name opens it. Other
  bookmarks and all history score 0.9, below the web fallback, which pages don't count against:
  a typed question still searches the web on Enter, as before.
- One row per site and title: a page visited under several addresses (YouTube's `&list=`,
  `&index=`) shows once, its best-ranked visit. A leading unread count ("(19) ") is dropped
  from titles first.
- A row: the title (else the address), the site without `www.` below it, history adds "visited
  3 h ago" (`util::age`, from mars-ext, shared with projects' "used …"); caption Bookmark or History; Zen's icon.
  Enter is `spawn.cmd {argv: [zen-browser, URL], app: true}`: a running Zen opens it in its
  window. With no Zen desktop entry installed (the profile folder outlives the package) no page
  rows are listed.
- Not here: open tabs (they need a browser extension).

## Open tabs in the browsers (`zen_tabs.rs`, `tabs.rs`)

- The browser startup hook (`mars/.local/share/mars/browser/startup.sys.mjs`, shared by the
  Firefox family) listens on `$XDG_RUNTIME_DIR/mars-browser/<app>/<pid>.sock`, one per browser
  process (`zen`, `firefox`…), and every one is asked. One request per connection, one line
  each way: `tabs` gives `{tabs: [{id, title, url, space, selected, last_used, …}]}` (http(s)
  only, no private windows; `space` is Zen's); `focus ID` selects the tab and answers `{ok,
  title}`, the title of its window afterwards. A refused connection (a browser that died), EOF
  or garbage (a hook from before this protocol) means no tabs. Core never deletes a socket:
  mars-theme does. A test core reads only `MARS_CORE_BROWSER_SOCKETS` (the folder holding the
  `<app>` folders).
- A tab row has the icon of its browser's window (the desktop entry of a window with that pid),
  else Zen's for a tab of Zen's folder, else none: a Firefox tab never shows Zen's icon.
- Asked once per open, at the first query with 3 or more letters, every socket at once, each
  with 500 ms to answer (a hung browser costs its tabs, never the typing); held until the launcher
  hides. Without the launcher shown (a test, ctl) they are dropped after the answer is shown.
- An open tab is closer to a window than to a page: score = match × 0.9 on title, site and
  address (windows are × 0.92), adjacent letters only, at most 3, ties to the newest
  `last_used`. Same 3-letter minimum as pages. A page whose URL is open in a tab is not shown as
  a page; a browser window whose title starts with the title of a shown tab that is its front tab
  (`selected`) is not shown as a window. Tabs don't count against the web fallback.
- A row: the title (else the address), the site and the space below it, caption "Switch to Tab",
  its browser's icon with the running dot. Enter is `launcher.focus_tab {zen: pid, tab}` (`zen`
  is any hooked browser's pid): the browser selects it
  (switching space), but it can't raise its own window on Wayland, so core then focuses that
  pid's window through `hypr.focus_window`: the one whose title is the title Zen answered, else
  that pid's most recently focused one (a tab that was unloaded answers before its page has a
  title, so Zen's window can still be called just "Zen Browser"). Tab ids are Zen's, passed back
  as they came. A refused (`{ok: false}`) or unanswered switch focuses nothing.
