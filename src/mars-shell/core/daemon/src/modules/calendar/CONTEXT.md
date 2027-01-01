# calendar: the read side

Facts the code can't show. INTERFACE.md 3.20. Goldens: `core/goldens/calendar.jsonl`.

## Files and secrets

- `$XDG_CONFIG_HOME/mars/calendars`: one calendar per line, `URL [COLOUR] NAME…`, `#` lines
  skipped; a `webcal://` link is read as `https://`. A colour not given is the next of
  `COLORS` by the line's position. The links are secrets (private iCal addresses): only their
  cache names leave this module, never the link, not even in a topic.
- The cache `~/.cache/mars/calendars/NAME.ics`, NAME the first 24 hex digits of the link's
  SHA-256. It is the user's own and is read even by a dev core:
  reading changes nothing. Bytes are read as python-icalendar reads them: UTF-8, keeping on
  past bad bytes.
- `$XDG_STATE_HOME/mars/timers.json` is the launcher's timers file; its timers and reminders
  join the agenda on the day they ring, as the panel shows them.
- The three folders are watched; a change gathers again (after a short settle, on the
  blocking pool), and so does midnight. A folder that isn't there yet is looked for again
  each minute.
- Days and times are in the `region` topic's zone (the system's until it says one); a new zone
  gathers again.

## Subscribing from a link

`com.marslinux.calendar.desktop` (hidden from the launcher) is the handler of
`x-scheme-handler/webcal` and `webcals`, found through its `MimeType` like any app without an
explicit default. Its `Exec` goes through the front door as `ui.open {panel: "calendar", args:
[link]}`; core does nothing with the link until the panel sends `calendar.add`, which only a press
of Add does: any page can open a `webcal:` link, so a click must never subscribe by itself.

## Topics

- `calendar`: loading, today, the hero (day, weekday, "November · Week 46"), the next event,
  the agenda's title for today.
- `calendar.list`: each calendar's cache name (as `id`), name, colour, and whose it is
  (Google, Outlook, iCloud, Fastmail, or the site's host without `www.`).
- `calendar.events/FROM/TO` (FROM..=TO, at most 62 days): each day's events and timers in the
  panel's order: all-day events first (they sort as 0), then events and timers by time, a
  stable sort. A topic with arguments exists while someone follows it.
- While `calendar` is in `ui.shown` every line is made again each second ("Now · 12 min left", Join turning primary 10 minutes before).

## Acting (acting.rs; `--allow calendar`)

`denied` on an observing core.

- `calendar.add {url}`: the url as events.link() reads it (trimmed, `webcal://` as
  `https://`). Downloaded through `util::http::Request` (User-Agent `mars-shell`, redirects
  followed, 60 s in all, any status but 200 fails) into the cache, then the
  line appended in the least-used colour (ties by COLORS order) under X-WR-CALNAME from the
  first 64 KiB (`\,` read as `,`; none: "Calendar"). Errors are the panel's words, code
  `failed`. The whole file is written again with its header, 0600 through a `.tmp` rename;
  the cache folder is 0700. No command timeout: the request bounds it.
- `calendar.remove {id}` (the cache name, as in `calendar.list`): the file written again
  without it, its cache deleted. The ui's arm-then-confirm stays in the ui.
- `calendar.join {id}` (an agenda row's id): the event's own link, found in what was gathered
  (the ui's `link` is not trusted), opened as `spawn.open` does (its default app, in an app scope).
- The watched folders bring the new list and events.

- Refresh: while `calendar` is in
  `ui.shown`, every calendar is downloaded again on the first second of showing and then
  every 10 minutes (checked on the tick); no download on wake and no stale state in the
  topics (the cache shows while it runs). It is a write to the user's cache, so an
  observing core never does it by itself; `calendar.refresh` (`--allow calendar`) does the
  same at once. A failed download keeps the cached file and logs one line (no link); the
  command fails (`Couldn't reach your calendars`) only when every calendar failed. A body
  equal to the cached file isn't written again, so an unchanged calendar doesn't gather
  again. A downloaded file reaches the agenda through the cache folder's watch. No command
  timeout: curl bounds each download.

## Recurrence expansion

The expansion follows icalendar 7, x_wr_timezone 2.0 and recurring_ical_events 3.9, which Rust
has no equivalent of, and is proven by goldens recorded from the old shell over made-up
calendars that use every feature.

- The window: from the first of the month two months back (31 days a month, then the first of
  that month) to 400 days after today.
- `series.rs` follows recurring_ical_events' `Series` closely and keeps its names
  (`EventAdapter`, `extend_query_span_by`, `move_recurrences_by`, `rrule_between`,
  `skip_core_modification` is `core_skips`): the core component and its modifications by UID
  and SEQUENCE (a missing SEQUENCE is -1), EXDATE by date or by recurrence id (UTC and local
  wall time), RDATE (periods too: their length replaces the event's), RECURRENCE-ID overrides
  and RANGE=THISANDFUTURE moves, the query span widened by the event's length.
- x_wr_timezone: a calendar's X-WR-TIMEZONE moves its UTC and floating times into that zone
  before anything else reads them. An X-WR-TIMEZONE that isn't a zone is left out with a log
  line: the times are read as they are written.
- Python datetime rules where they decide something, kept on purpose:
  - two aware times in one zone compare by wall time, across zones by instant;
  - a set of values is made comparable as recurring_ical_events does: all dates stay dates,
    otherwise all become datetimes in the first zone found (a date as its midnight);
  - a date minus a timedelta loses only the whole days (python ignores the seconds: Aug 1
    minus 56 h is July 30); a time moves on the wall clock;
  - an aware EXDATE never equals a naive recurrence id.
- RRULE text is first rewritten as python-icalendar writes it back (vRecur.to_ical(), what
  recurring_ical_events reads): parts without `=` dropped, names uppercased, the last of a
  repeated name kept, in vRecur's canonical order (the rest by name), numbers as numbers,
  words uppercased. Repeated identical rules count once.
- Then dateutil's rrulestr: a negative COUNT is taken out, so the rule ends at its UNTIL or
  never. An UNTIL of the other kind than
  DTSTART (aware vs not) is an error, which recurring_ical_events' create_rule_with_start
  repairs once (all-date events: UNTIL cut to its date; floating: its last character
  dropped; aware: a date gets T000000, then a Z); if that fails, or the rule
  uses something `rrule.rs` hasn't built (HOURLY, MINUTELY, SECONDLY, BYWEEKNO, BYEASTER), the
  rule is left out with a log line: the event shows once, at its start.
- dateutil's own UNTIL check reads a date UNTIL as its naive midnight; the rule set's
  DTSTART is kept unless it is past every rule's UNTIL; RDATEs and DTSTART are sorted and
  each kept once.
- Only top-level VEVENTs are read; one with no DTSTART is left out with a log line, and the rest
  of its calendar shows. Only a file that isn't a calendar is skipped whole.
- Cancelled events (STATUS) and ones the calendar's owner declined (an ATTENDEE equal to
  `mailto:` + X-WR-CALNAME, PARTSTAT DECLINED) are left out. A missing title is "Untitled".
- An event's key is `{start timestamp}|{title}` with the timestamp printed as a
  float (`1763280000.0`).
- An event shows on every local day it covers, its end exclusive.
- The Join link is the first meeting link (Zoom, Google Meet, Teams) found in URL,
  X-GOOGLE-CONFERENCE, LOCATION, then DESCRIPTION, trailing `.,);` trimmed.

## ical.rs

iCalendar (RFC 5545) as python-icalendar reads it for the panel: lines unfolded (CRLF or LF;
a line starting with a space or tab continues the one before), components nested,
properties with their parameters (quoted values too), and the value types the panel uses:
DATE, DATE-TIME (TZID, Z, or floating), DURATION as a timedelta (days may be negative; its
`seconds_part` is timedelta.seconds, the part under a day), text with its escapes, and the
comma lists of EXDATE and RDATE (one TZID for all; an RDATE period comes back as its start
and its length).

Time zones: a TZID that names a zone of the system's tz database is that zone
(python-icalendar 7 asks zoneinfo first; spaces and a leading `/` forgiven). Any other TZID
takes its VTIMEZONE's STANDARD offset when it has one. That is a simplification:
icalendar builds the whole VTIMEZONE with its DST rules; no calendar in the goldens needed
more. A zone unknown both ways reads as floating. A wall time in a DST gap or fold takes
the offset before it (Python's fold 0). A zone counts as UTC by its name (`UTC`, `Etc/UTC`,
`Z`), as x_wr_timezone's is_UTC does.

## rrule.rs

RRULE expansion as python-dateutil's `rrule` does it (what recurring_ical_events uses):
periods of the rule's frequency from DTSTART, the days of each period filtered by the BY*
parts, the times from BYHOUR/BYMINUTE/BYSECOND (DTSTART's by default), BYSETPOS over a
period's instants, COUNT and UNTIL. It works on wall times; the caller attaches the zone, as
dateutil's `replace(tzinfo=...)` does, and says when a wall time is past UNTIL.

Built: YEARLY, MONTHLY, WEEKLY, DAILY with INTERVAL, COUNT, UNTIL, WKST, BYMONTH,
BYMONTHDAY (negative too), BYDAY (ordinals only for MONTHLY and YEARLY, within each BYMONTH
month when there is one; for WEEKLY and DAILY an ordinal weekday counts as a plain one, as
in dateutil), BYYEARDAY, BYSETPOS, BYHOUR, BYMINUTE, BYSECOND, and dateutil's defaults when
no day part is given (YEARLY: DTSTART's month and day; MONTHLY: its day; WEEKLY: its
weekday). An empty part (a trailing `;` too) is an error, as dateutil's split is. A rule
that matches nothing ends at dateutil's MAXYEAR (9999).

## view.rs

The panel's texts at a moment: event_sub (an all-day event of several days says
"day N of M"; one on now says what's left), join_style (hidden without a link or when over,
primary from 10 minutes before the start, else a pill), show_next (the timed event on now,
or the next one today or tomorrow), timer_sub and countdown (under an hour to the second,
rounding up as `int(secs + 0.999)`), show_hero, and the agenda's day title.

## Goldens

`goldens/calendar.jsonl` was recorded from the old shell's gather() on the made-up calendars in
`goldens/calendar/` for several "today"s and two local zones, with `date.today()` shimmed.
Its `edges` calendar sits on the windows of those todays (from 2026-08-01, 2026-07-01,
2026-12-01; to 2027-12-20, 2027-12-05, 2028-04-04). `bad-zone`, `negcount`, `negcount-floating` and
`no-start` each hold one bad line; the old shell lost those calendars whole, and their events were
added to the recording when a bad line came to cost only itself. Never regenerate the goldens to
make a test pass.
