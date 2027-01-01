# notify: the notification server (INTERFACE 3.4)

The desktop's notification server, the history, the toasts and their timing, what each app may
do, the quiet times, and the words the center shows. The ui only draws: whatever must happen with no ui (a toast's
time running out, a transient note closing, the app hearing what became of its notification)
happens here. `tests.rs` checks `parse`, `sync_key`, `one_time_code` and `sanitize` against `goldens/notify.jsonl`.

`center.rs` has no clock and no bus: time comes in as `now`, and what has to go out (D-Bus
signals, the OSD, the clipboard, the saved choices) comes back as `Out`s for the module to do. That
is what lets `tests.rs` drive the timing with made-up instants. The same goes for the wall clock:
`night.rs`, `holds.rs` and `choices.rs` are given the time.

## Topics and files

- `notify.list`: the history, newest first by the time each note was posted, not by arrival. `notify.toasts`: newest first; a note that is also
  in the history is only `{id}`, a transient one (never kept) is the whole row.
- `notify`: the rest of what the ui draws.
  - `dnd`, `dnd_until`, `dnd_from`: Do Not Disturb. `dnd_until` is the unix second a timed one
    ends, null when it is off or on until turned off; `dnd_for` how long was asked for (`"morning"`,
    seconds, or null), so nobody has to guess it from the time. `dnd_from` is where it last changed:
    `notify.dnd`'s `from` ("center", "settings"), "" for a key or the front door, "saved" as read
    back at start. The inbox follows it to ask whether to pause Slack too, and asks only when it
    isn't "saved".
  - `quiet`: null, or `{holds, night_ends, waiting}`. `holds` names every hold in force, the one to
    say first in front; `waiting` counts the kept notes held back and not seen yet.
  - `missed`: null, or `{count, hold, text}`, the one line for what came while it was quiet. `hold`
    is null when several holds share the count. `text` is what the OSD said.
  - `calls {apps: {key: M}, others: M, only_one_app_shares}`, M `{shows, rings, without_its_words}`:
    what a call does now.
  - `while_sharing`, `night {on, days, from, to}`: two of the quiet times as chosen.
  - `while_locked`, `while_locked_apps [{name, icon}]`: the kept notes that came since the
    compositor locked, and whose they are, newest first, each once. Never what they say, and none
    in a quiet time. A replaced
    note counts once, one its app closes stops counting, and unlocking starts over.
  - `server` is `starting`, `owned` or `lost` (another server took the name, listened for from
    before core asks for it).
- `notify.apps`: who sent something in the last 7 days or has a choice, busiest first: `{id, name,
  icon, count, level, until, sound, stays, in_quiet}`. Made only while someone follows it, and never
  emptied when they leave: until its first publish it is `ready: false`, which is how the page knows
  "no app yet" from "not known yet".
- Pictures sent as raw pixels are written to `<core dir>/notify/<id>-<n>.png` and removed once
  no note uses them.
- `$XDG_STATE_HOME/mars/notifications.json`: `{dnd, until, for, night_off_until, apps: {key: choice}}`. A
  timed DND or choice that is past at start reads as over. A file that can't be read mutes nothing.
- `$XDG_STATE_HOME/mars/notification-counts.json`: per app its name, icon and a count per day, for
  the user only (0600), never a word of a note. Written within 5 minutes of a new count, at once with
  a choice; so any stop, a normal one too, loses at most 5 minutes of counting.
- `writer.rs` writes both files, one at a time and only ever the newest state of each. The new state is
  published and shown without waiting for the disk; only the answer to the command that changed a
  choice waits, and says so when it couldn't be saved (the choice then lasts until core stops). An app's
  choice writes the counts first, so once it is answered both are kept. Core
  doesn't wait for a write when it stops: a choice not answered yet can be lost, a file never broken.
- `settings.toml` `[notifications]`: `while_sharing`, `night`, `night_days`, `night_from`,
  `night_to`. The game and mirroring switches are the game mode's and the arrangement's own, and the
  lock screen's is idle's: Settings shows them in two places, and each has one home.
- Rows carry `ts` only; the UI words the age with `Format.ago`.

## Who sent it, and what it may do

`origin.rs` gives every note an `Origin`. An app's has a key, the thing a choice and a count hang on:

| Note | Key |
|---|---|
| of an installed app | its desktop entry's id, `zen.desktop` |
| of anything else | `name:` and the app name in lower case |
| of an app inside another (the VIA separator) | the outer key, `/`, the inner name |
| with the hint `x-mars-app-key` | the hint's words: `inbox/slack`, `inbox/phone`, `link/PACKAGE` |
| with no name at all | `other` |

Mars's own notes have no key, so no choice can reach them and they are never counted or listed,
whatever key is asked for. They are what core posts, and what carries `x-mars-own` (a true boolean,
and no `desktop-entry`). In a quiet time an own note waits like any other unless it is critical or its
post says `shows_in_quiet`.

**An own note that passes every quiet time and has words the person typed or named** (a timer's label,
the network and server in a VPN warning) says it a second way, for a screen others see:
`notify.post`'s `said_to_others {summary, body}`. One that doesn't pass needs none: it is held then. `rules.rs` decides with the same question it
asks for an app's words, `Holds::others_see_the_screen`. Mars's fixed words (the battery's) have none
and stay. So a reminder on a shared screen is "Reminder" with its time and buttons.

`x-mars-own` is a convenience, not a security boundary: any program on the session bus can send it, as
it can send any app name. The scripts that do: `mars-app`, `mars-hypr-plugins`,
`mars-screen-lock`, `mars-screenshot`, `mars-sleep`, `mars-toggle-screen-record`, `mars-power-bench`,
`mars-desktop-recover`, `setup.sh`, mars-undo, mars-dictate, and the installers of mars-camera,
mars-dictate, mars-inbox and mars-link; mars-link's own notices and core's hotspot doorbell too.

**A choice** (`choices.rs`, `notify.app`): `level` show, quiet (into the center, no toast, no sound) or
off (dropped: not kept, the app hears it closed), with `for_s` for a while; `sound`; `stays` (the toast
waits to be dismissed); `in_quiet` (shows during Do Not Disturb and every other quiet time). An app that
calls its note critical passes no quiet time by that: chat apps and web pages do it for ordinary news.

**Any client may change these**, as with every other setting. Settings itself is a `ctl` client, and a
program running as the user could write the files directly, so a rule by role would lock out only the
page. What a caller sends is bounded instead, and refused (`bad_request`) rather than clamped: a key of
1 to 100 characters, 1 second to 7 days, `failed` past 500 apps. `notify.count` is for core's modules
alone: a count comes from a note, never from a caller.

`rules.rs` answers what a note may do from its origin, the choice and the holds. A call is asked about
in the same function (`calls` in the topic), so its card and its ring can't drift apart.

## Quiet times

`holds.rs`: six holds, each true or not, and any of them holds every note back: Do Not Disturb; a
screen being shared, recorded or mirrored; a game in front; the night. A held note is kept without a
toast or a sound, and is not replayed.

- **Sharing** is the `capture` topic: every app that is live there, and one that stopped a moment ago
  unless it only took a picture. Without the mars-capture plugin Hyprland names nobody, and a share of
  a screen where nothing moves looks over after half a second. `capture` leaves out Mars's own
  recorder, so **recording** is `record.on`. A share of one window counts too: the toasts are not in
  it, but the sharer is being watched while they read them.
- **Mirroring** is `arrangement`'s `mirroring` with `choices.quiet_while_mirroring`. **Game** is
  `gamemode.holds_notifications`, which follows the focus.
- **Night** (`night.rs`) is wall-clock: from a time on the chosen days to the next such time, which may
  be the next morning. The day is the one it starts on. It is worked out afresh from the clock each
  time, in the `region` topic's zone, so a clock change, a new zone or a sleep through the end need
  nothing of their own. `util/wall_alarm.rs` (a timerfd that also fires when the clock is set) wakes
  the module at the next start or end; nothing polls.
- A share, a recording, mirroring and DND take the toasts that are up away; a game and the night leave
  them.
- **At start** (`first_look.rs`) nobody has said yet who sees the screen, so an app's pop-ups wait until
  `capture` has `looked` and `record` and `arrangement` have published, 3 s at the most: a missing
  plugin can't silence Mars. A core that restarts in the middle of a share would show their words
  otherwise. An own note that passes every quiet time doesn't wait; its `said_to_others` shows meanwhile.
- **While others see the screen** an app let through with `in_quiet` shows without its words: the row
  in `notify.toasts` has the app, "New notification" (a call: "Incoming call" and its buttons) and
  nothing else (`x-mars-app-name` gives the app when it isn't the sender: a phone's "Chat", never "Chat
  on Alice's phone"), so the ui never holds text it must not draw. `notify.list` keeps them all.
- **Turn Off for Now** (`notify.lift`) ends what holds at that moment and nothing after it: those apps'
  shares until they stop, this game until it closes, this night until it ends (kept over a restart). A
  second app that starts to share holds again. It never ends DND, which has its own switch; turning DND
  off by hand inside a night ends that night too, or nothing would seem to happen.
- **Afterwards** (`unseen.rs`): when the last hold has been gone 5 s, the notes that waited become one
  line, `missed`, and one OSD pill. The 5 s keep a player who switches windows from hearing it each
  time, and a note is counted once by its id. No pill when the user ended the quiet by hand (they are
  looking) or while locked. The center shows it while
  open and closing the center clears it.

## The bus

- Name: `org.freedesktop.Notifications` in the live profile, or in a dev or test core given
  `--allow notify`, replacing the current owner and letting a later one replace us.
  `org.mars.DevNotifications` otherwise, taking nothing from anyone, so the live shell's server
  is never touched. Dismiss, clear, invoke and DND act on whichever name is served; a dev core's
  DND file is its own scratch state dir's.
- The module has its own connection, so a restart drops the name. Calls reach the module's
  task in order through one channel; `Notify` waits there for its id.
- Hints are unpacked so that every integer type is an int, a double
  is truncated, `image-data` (also `image_data`, `icon_data`) is `(iiibiiay)`.
- A malformed urgency fails the call with a D-Bus error.

## A note

- The app's name and icon come from its desktop entry: the `desktop-entry` hint, else the app
  name; `ENTRY.desktop`, then the lower-cased one.
- `icon_is_app` is whether an installed app wears the icon: a caller may name any theme icon
  (`dialog-warning`), and only an app's goes on the ui's icon tile.
- A client that bundles several apps puts the real app name ahead of the summary, split by
  U+2063 (`"App" VIA "Name"`): the app becomes that name and the group `id/name`.
- Default timeouts: low 4 s, normal 6 s, critical until dismissed. An app's timeout of 0 also
  means until dismissed.
- Picture: image-data first, then image-path, then an `app_icon` that is really a file (a path
  or a `file://` URI). A `file://` URI with a host other than `localhost` skips the picture only.
- Sync keys (`x-canonical-private-synchronous`, `synchronous`, `x-dunst-stack-tag`) are kept as
  `NAME:VALUE`, so the same value under another hint name doesn't collide. A live `replaces_id`
  wins over the key. `notify.post`'s `key` is an `x-canonical-private-synchronous` key, so a
  `notify-send -h string:x-canonical-private-synchronous:KEY` and a post replace each other.
- `x-mars-no-toast` (ours) files a note without a toast or a sound: news the person has had
  elsewhere, as a phone's older notifications when it links. A toast of that note still up shows
  the new words and keeps its time.
- `x-mars-own` and `x-mars-app-key` (ours): "Who sent it" above. An app that changes its key in the
  middle of a note's life changes which choice it follows.
- `x-mars-posted-ms` (ours) is when the note was posted, when that isn't now; a time to come is
  taken as now. It is the row's `ts` and the note's place in the history.
- Ids run 1, 2, ... and wrap after u32::MAX back to 1, never 0.
- `notify.post` with `transient` is `notify-send -e`: closed when its toast goes, never kept.
- `notify.withdraw {key}` closes the live note under a post's key as its app would (reason 3):
  for a module whose warning stopped being true. A critical note stays until dismissed, so
  without it "Battery critical" was still up long after the charger went in.
- `notify.post` with `actions` ([[key, label]]) and, from a module only (a caller without a
  role), `answer_to` (a verb): invoking one of its actions also tells that verb `{id, key}`, so
  the module hears the answer without a bus round trip to our own server. A `default` key is
  a click on the note's body, as over D-Bus, not a button.

## Toast timing

- A toast whose time is up goes to the center without a signal; a transient one is closed
  with reason 2 (dismissed).
- A click on a resident note's body puts its toast away and keeps the note; a button of its
  leaves the toast up.
- At most 3 toasts; beyond that the oldest goes to the center.
- While the pointer is on the toasts they wait; once it leaves, each gets max(1.5 s, half its
  whole timeout), not half of what was left.
- A toast hidden while under the pointer gets no "leave", so the hover ends with the last toast.
- Opening the center takes the toasts away as if their time was up: transient ones are closed.
- A transient note that shows nowhere is closed at once.
- A choice of `stays` drops the timer, as a timeout of 0 does.
- The history keeps 50; the oldest is closed with reason 1 (expired): nobody dismissed it, and
  senders undo things on a dismissal. A late note older than all 50 is the one closed, and never
  toasts.

## Inline reply (KDE's convention, not in the specification)

- Advertised as the capability `inline-reply`. A note whose actions include `inline-reply` gets
  no button for it: its row has `reply {label, state, text, error}` and the card opens a field.
  `notify.reply {id, text}` emits `NotificationReplied(id, text)`, which a client finds on the
  same interface and path as `ActionInvoked`. Nothing else is emitted and the note is not
  dismissed: only the app knows whether its message went.
- The app answers with what it already can: closing the note (`CloseNotification`) means sent,
  and the card shows `sent` for `SENT_SHOWN_FOR` before it goes (the note is no longer live, so
  it takes no actions meanwhile); replacing it with the hint `x-mars-reply-error` (plain words)
  means failed, and the text comes back in the row so the card can offer it again. Any other
  replacement (a new message while sending) keeps the state. The hint is ours; KDE's servers
  close the popup on reply and have no way to hear of a failure.
- A client that never answers leaves the card at `sending` until it is dismissed; mars-inbox is
  the only client that asks for a reply today.
- While a field is open the toasts are held through `notify.hold`, as under the pointer.

## Sounds and flashes

A note sounds (`sounds.play`) when it is newly shown as a toast: not when it replaces a note
still shown by id or sync key (a progress note updating itself), not when a hold or the app's choice
keeps it quiet, not while the center is open, not when a hook took it. A burst makes one sound
(`sound_limit.rs`): one app sounds at most every 10 s, and any two sounds are 1 s apart. The hint `suppress-sound` silences
it; `sound-file` (an absolute path) plays that file; `sound-name` plays that event when it is
one of sounds' events; else critical plays `dialog-warning`, category `im.received` or `im`
`message-new-instant`, anything else `message`. `notify.post {suppress_sound: true}` is the
hint for core's own notes: a module that plays a dedicated sound (setup's `complete`, power's
`battery-low`) posts its note with it.

What may sound flashes too, if that is on (accessibility/CONTEXT.md): `Out::Flash` goes out at the same moment, before
the hint and the limits are looked at. A post with `flashes: false` doesn't: a screenshot's card, which the person just
made, and a timer's, whose ring flashes.

## Hooked notes

An extension that shows some notifications' news itself (claude's card, for Claude Code's
"Claude needs your permission") answers them through the `notify.incoming` hook (`hooks.rs`, ext/CONTEXT.md): the
note's `id`, `again` (asked a second time after a `wait`), `app`, `app_id`, `summary` and `body`
go to each running extension that named its app or app id (any case), and `cancel` is shown
already (closed at once with reason 1, neither toasted nor kept), `wait` a maybe (asked again
300 ms later, when a maybe counts as no), `pass` or silence within 200 ms not shown. Hooked notes are asked side by side and
handed back in the order they came (`hooked.rs`), so the runner goes on with everything else
meanwhile; one closed while it waited is dropped. Its picture file counts as used while it is
out at the hooks (`pictures_at_hooks`), so the sweep after each turn keeps it.

## The body

`<img>` dropped, each run of space holding a `<br>` or line break made one `\n`, then kept as
markup if Pango would accept it, links to http, https and mailto allowed too. Well-formed markup
with any other tag, attribute or link loses all its tags; what isn't well-formed is escaped as well.
Each break stays one `\n`, because Qt's line cap counts every line. "Would Pango accept it" is GMarkup's
well-formedness (entities, nesting, names, attributes) plus Pango's own tags and `<span>`
attributes; Pango wraps the text in `<markup>` unless it starts with that tag. Colour names are CSS's;
Pango's own table is X11's, a superset.

The card shows the body as Qt's StyledText, which is no XML reader, so what is checked here is
written again for it:
- It knows no comment, CDATA or `<?..?>`, and shows a link inside one. They are left out, CDATA's
  words kept as escaped text.
- It ends an attribute at either quote, whichever began it, and hands the address on with its
  entities undecoded. A link is written as its `href` alone, quotes percent-encoded and `&` left bare.

## One-time codes

4-8 digits, or 3+3 split by a space or dash, not part of a longer number (`4,500.00`,
`10:45`) or a word (`XX4321`), nor an amount or the end of a card number, in a text that
also says what it is ("code", "OTP", "sign in", ...). Markup is blanked first. `\d` is
any Unicode decimal digit. The lookarounds the regex crate lacks are done by
hand, in the order a backtracking engine tries them: the split form first at each start, then
the longest run.

The goldens have the old rule, which missed a code with a full stop after it ("Your OTP is 123456.")
and took the 4321 of a card, so the test passes over the codes of texts where a number touches a
letter or `.,:-`.

A chat app's own find goes before ours: mars-inbox's action `copy:CODE` is about the newest line of
a note that holds several, and has read a mail whole where the body is only its start.

`notify.code` has the newest one for ten minutes from when it was posted (the phone tells of its
notes again each time it links, with their own time), whatever became of its note: many are swiped
away before the code is typed. Zen offers it under the field that asks for it
(`share/mars/browser`). Never one of an app that is off, nor of Mars's own notes. `domain` is the
site a message says its code is for, in the form browsers and phones agreed on, "@example.com
#123456" on the last line. `hidden` while others see the screen.

Android 15 and later can keep the words of a notification with a code from Mars Link (its app op
`RECEIVE_SENSITIVE_NOTIFICATIONS`): such a one comes without its code.

## Pictures

8 bits, and `alpha` alone says RGB or RGBA (the
bits and channels fields are not read). Scaled bilinear to fit 160 px, never up, then the middle
square cut out. The PNG is stored, not compressed: at 160 px
it is ~100 KB in tmpfs for the seconds to minutes a notification lives, and it needs no image
crate. It is written in the blocking pool.

## Copying a code

`wl-copy --sensitive` is fed the code on stdin, so it is in no command line, which every program can
read, and not in the clipboard history. It stays running to serve the clipboard; its first process forks and exits at
once, and is reaped off the module's loop.

## The front door (INTERFACE 2.10)

`send notifications dismiss-latest|dismiss-all|dnd [on|off|toggle]|clear`. For `dnd`, any word
but `on` or `toggle` means off.
