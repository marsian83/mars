# notify: the notification server (INTERFACE 3.4)

The desktop's notification server, the history, the toasts and their timing, Do Not Disturb,
and the words the center shows. The ui only draws: whatever must happen with no ui (a toast's
time running out, a transient note closing, the app hearing what became of its notification)
happens here. `tests.rs` checks `parse`, `sync_key`, `one_time_code` and `sanitize` against `goldens/notify.jsonl`.

`center.rs` has no clock and no bus: time comes in as `now`, and what has to go out (D-Bus
signals, the OSD, the clipboard, the DND file) comes back as `Out`s for the module to do. That
is what lets `tests.rs` drive the timing with made-up instants.

## Topics and files

- `notify.list`: the history, newest first. `notify.toasts`: newest first; a note that is also
  in the history is only `{id}`, a transient one (never kept) is the whole row.
- `notify {dnd, dnd_until, server, dnd_from}`: `dnd_until` is the unix second a timed DND ends
  (`notify.dnd {on: true, for_s}`, the center's hour choices), null when DND is off or on until
  turned off. Any other way of setting DND (`on` without `for_s`, the front door) clears it. The
  end is wall-clock and rechecked at least once a minute, so a suspend can't stretch it. `server` is `starting`, `owned` or `lost` (another server
  took the name). `dnd_from` is where DND last changed: `notify.dnd`'s `from` ("center" from the
  center's button), "" for a key or the front door, "saved" as read back at start. The inbox
  follows it to ask whether to pause Slack too, and asks only when it isn't "saved".
- Pictures sent as raw pixels are written to `<core dir>/notify/<id>-<n>.png` and removed once
  no note uses them.
- DND lives in `$XDG_STATE_HOME/mars/notifications.json` as `{"dnd": bool}`, plus `until` (unix
  seconds) for a timed DND; one already past at start reads as off.
- Rows carry `ts` only; the UI words the age with `Format.ago`.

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
- At most 3 toasts; beyond that the oldest goes to the center.
- While the pointer is on the toasts they wait; once it leaves, each gets max(1.5 s, half its
  whole timeout), not half of what was left.
- A toast hidden while under the pointer gets no "leave", so the hover ends with the last toast.
- Opening the center takes the toasts away without closing transient ones (they stay live).
- With DND on, only critical notes toast; a transient note that shows nowhere is closed at once.
- While `gamemode.holds_notifications` is true (followed through the `gamemode` topic, read at
  start too) a new note is treated as under DND, and only that: it is not DND. `dnd`, `dnd_from`,
  the DND file and the OSD pill don't change, toasts already up stay, and when the flag drops
  nothing is replayed. The inbox follows `notify`'s `dnd` only, so it must not hear of the hold
  or it would ask about pausing Slack. Nothing reads the hold, so it is not published.
- The same hold, from the `arrangement` topic: while `mirroring` and
  `choices.quiet_while_mirroring` are both true (a screen shown to others).
- The history keeps 50; the oldest is closed with reason 1 (expired): nobody dismissed it, and
  senders undo things on a dismissal.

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

## Sounds

A note sounds (`sounds.play`) when it is newly shown as a toast: not when it replaces a note
still shown by id or sync key (a progress note updating itself), not under DND unless critical,
not while the center is open, not when a quieter took it. The hint `suppress-sound` silences
it; `sound-file` (an absolute path) plays that file; `sound-name` plays that event when it is
one of sounds' events; else critical plays `dialog-warning`, category `im.received` or `im`
`message-new-instant`, anything else `message`. `notify.post {suppress_sound: true}` is the
hint for core's own notes: a module that plays a dedicated sound (setup's `complete`, power's
`battery-low`) posts its note with it.

## Quieters

A module that shows some notifications' news itself (the Claude pop-up, for Claude Code's
"Claude needs your permission") registers a quieter that answers per notification: shown
already (it is closed at once with reason 1, neither toasted nor kept), not shown, or maybe
(asked again 300 ms later, when a maybe counts as no). A registry, not a command: the verdict
is needed synchronously as the notification arrives, and a quieter only reads its own module's
state. The registry is made once with the module list (`modules/mod.rs`) and handed to the modules
that use it (notify, claude, the test module) when they are constructed, so it outlives
module restarts; a restarted module registers again under its id, replacing its old quieter. A quieter that panics takes the notify module down with it (the supervisor restarts it);
the list is never locked while a quieter runs, so a panic can't poison it.

## The body

`<img>` dropped, each run of space holding a `<br>` or line break made one `\n`, then kept as
markup if Pango would accept it, else made plain text (tags dropped, the rest escaped). Each
break stays one `\n`, because Qt's line cap counts every line. "Would Pango accept it" is GMarkup's
well-formedness (entities, nesting, names, attributes) plus Pango's own tags and `<span>`
attributes; Pango wraps the text in `<markup>` unless it starts with that tag. Pango has no
`<a>`, so a body with a link becomes plain text today. Colour names are CSS's;
Pango's own table is X11's, a superset.

## One-time codes

4-8 digits, or 3+3 split by a space or dash, not touching digits or `.,:/-`, in a text that
also says what it is ("code", "OTP", "sign in", ...). Markup is blanked first. `\d` is
any Unicode decimal digit. The lookarounds the regex crate lacks are done by
hand, in the order a backtracking engine tries them: the split form first at each start, then
the longest run.

## Pictures

8 bits, and `alpha` alone says RGB or RGBA (the
bits and channels fields are not read). Scaled bilinear to fit 160 px, never up, then the middle
square cut out. The PNG is stored, not compressed: at 160 px
it is ~100 KB in tmpfs for the seconds to minutes a notification lives, and it needs no image
crate. It is written in the blocking pool.

## Copying a code

`wl-copy -- CODE` stays running to serve the clipboard; its first process forks and exits at
once, and is reaped off the module's loop.

## The front door (INTERFACE 2.10)

`send notifications dismiss-latest|dismiss-all|dnd [on|off|toggle]|clear`. For `dnd`, any word
but `on` or `toggle` means off.
