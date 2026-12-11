# A device's notifications on the laptop (`notifications/`)

Device → laptop only. The app (`../../../app/CONTEXT.md`, "Notifications on the laptop") picks
which notifications travel; the laptop shows what it is told through
`org.freedesktop.Notifications` (mars-shell's notify module) and routes the answers back.

## Packets

Device → laptop:
- `mars.notification {key, app, appName, title, text, icon?, actions: [{id, label}], reply?:
  {id, label}, chat, silent, clearable, posted?}`: posted or updated. `key` is Android's notification key,
  `app` the package, `icon` the 16-hex hash of the app's icon PNG (`hash::hash_of`). Read by
  `note.rs`: title 300, text 4000, labels 60 characters, at most 3 actions; no key, a bad
  package or no words drops it. `posted` (ms) tells a dismissed note from one posted again
  with the same words.
- `mars.notification.removed {key}`: gone on the device (any reason).
- `mars.notification.active {keys}`: sent after the batch a link opens with (or a `.resend`);
  every shown note of that device not listed is closed. A packet that finds the queue full
  is dropped, and once the queue is empty the devices are asked to send everything again.
- `mars.notification.icon {app, icon, png?}`: the answer to an ask. No `png` means the device
  can't serve it; the ask is dropped. Saved only when that device was asked for that icon;
  refused over 128 KiB, not a PNG, or not matching its hash.
- `mars.notification.replied {key, error?}`: what became of a reply.

Laptop → device: `mars.notification.action {key, action, label}`, `.reply {key, action, label,
text}` (text at most 4000 characters; `action` is the index, `label` its title so the device can
find it if the index moved), `.dismiss {key}`, `.icon.ask {app, icon}`, `.resend {}` (send every
active notification again, silent, then `.active`).

## Icons (`icons.rs`, `asks.rs`)

- An ask is stamped: one device is asked at a time; another ask goes out after 30 s, or when
  that device links again; an ask unanswered for 10 minutes is given up. Forget drops a device's
  asks, never leaving an empty entry.
- Kept in `notification-icons/APP-HASH.png` in the state folder, shared by every device, with
  `uses.json` (which devices showed each icon, last use in hours). Up to 3 icons per app (two
  devices with different icons of one app keep both), 200 in all, the least recently used
  dropped. Forget drops the icons only that device used; a PNG `uses.json` doesn't list is
  removed at start.

## On the desktop

- App name "Phones and tablets", icon `phone-symbolic`, the summary `"<App> on <device>"`
  U+2063 title, so notify shows the device's app as the app and groups by app and device. No
  title: the text is the heading. The body is escaped (notify reads bodies as markup).
- The app's icon is the note's picture (`image-path`); a note whose icon isn't saved yet shows
  without and is replaced, silently, when it arrives.
- `resident`: an action press leaves the note; the device's own update or removal closes it.
  No `default` action, so a click only hides the toast.
- `silent` (the device wouldn't sound, or the link-open batch) → low urgency and
  `suppress-sound`. `chat` → category `im.received`.
- A reply is the `inline-reply` action. `NotificationReplied` sends `.reply`; `.replied` without
  `error` closes the note (notify shows "sent"), with one replaces it with `x-mars-reply-error`.
  A device that isn't linked gets "<device> isn't connected" at once, a note without a reply
  action "This notification no longer takes a reply". An id not in the book is another app's
  (mars-inbox asks replies too) and is left alone; a device that doesn't answer within 15 s
  gets an error on the note (`replies.rs`); a note whose words aren't in memory (daemon
  restarted, device not linked since) can't show an error.

## The book (`shown.rs`)

- Per device, key → laptop id, a fingerprint of what was shown (everything but `silent` and
  `clearable`), clearable, and the actions' and reply's ids and labels. Kept with the dismissed
  list in `$XDG_RUNTIME_DIR/mars-link/notifications.json` (no runtime folder, or `--state`: not
  kept), so a daemon restart neither duplicates nor orphans notes and a reboot starts clean.
  Titles and texts live only in memory.
- An update with the same fingerprint changes nothing; another replaces the note by id.
- The book belongs to one server: its unique bus name is kept, and another owner (the shell
  restarted, its ids start over) empties it, so a stale id never replaces another app's note.
  If that dropped notes, every linked device that lists `.resend` is asked for its notes once a
  server owns the name again.
- `NotificationClosed` reason 2 (the person dismissed it) sends `.dismiss` when clearable and
  remembers key, fingerprint and post time (200 per device, kept with the ids): the same notification sent again
  by a link opening is dismissed again, not shown. Expiry and our own closes only drop the id.
- At most 40 notes a device; the oldest is closed here, not on the device.
- A link dropping leaves the notes: they are still true on the device, and a Wi-Fi blip would
  otherwise close and re-toast all of them. The next link's `active` tidies up. Actions while
  unlinked go nowhere. `Forget` closes every note of the device.

Contents are never logged.
