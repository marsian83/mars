# region

Settings > Date & Language (INTERFACE 3.25b). Facts the code can't show:

## Two topics

- `region` is what the whole shell follows and starts from files only (`/etc/localtime`'s link,
  `/etc/locale.conf`, settings.toml). timedated is bus-activated and exits when idle, so reading
  it at start would start it on every login.
- `region.page` is worked out only while the page follows it. Its city tables, language list and
  bus connection are dropped when the page closes, and the freed memory is handed back to the
  system. While open it follows timedate1's and timesync1's PropertiesChanged, so a change made
  in a terminal shows up without asking again.

## Time

- Before each timedate1 or locale1 call, core asks polkit for that call's action itself
  (`util::permission`). Those services wait only 25 s for polkit's answer (sd-bus's default), so
  a password typed slower than that was accepted and changed nothing. The stock policy is
  `auth_admin_keep`: polkit remembers the yes for core for about five minutes, and the service's
  own check finds it. Where an admin made the action plain `auth_admin`, the person is asked
  twice. A dismissed ask is `denied`.
- `turn_clock` is a distance and `SetTime` is called with `relative` true: with a time of day, the
  seconds spent typing the password would be lost from the clock. timedate1 refuses it while
  network time is on. The minutes asked are minutes on the clock's face: across a daylight-saving
  change that is an hour more or less than the time that passes.
- The last check is timesync1's `NTPMessage`: field 11 is when the last server reply arrived.
  timesyncd exposes no "last synchronised" time. Zero means no reply since it started, and its
  service is absent while network time is off.
- Windows keeps the hardware clock in local time and Linux in UTC, so each moves the other's clock
  after a restart. `windows_time` is timedate1's `LocalRTC`. Mars changes its own side because the
  other fix is a registry edit in Windows. A Windows disk is one that has an NTFS or BitLocker
  partition on an inside drive, read from udev's data, so nothing is mounted.
- A city is saved by its id ("IN.16 Nashik", state code and name) in `[clock] city` and counts only
  while the system's zone is that city's: a zone changed elsewhere shows that zone's own city.
  Former zone ids ("Asia/Calcutta") are resolved through `tzdata.zi`.
- The tables, the search and the map lookup are `core/places`, shared with the installer.
- The UI's clocks follow a new zone because Format reads `region`'s `time_zone`
  (ui/src/design/CONTEXT.md).

## Language and formats

- A locale has to be made before it can be set, and making one is root's work with no system
  service, so it goes to `/usr/lib/mars/root/locale` over `/run/mars/locale.sock` (`mars-locale.socket`,
  wheel may connect, one connection at a time): one line "LANGUAGE FORMATS", one answer line,
  "ok" or the reason. The helper checks both names against `/usr/share/i18n/SUPPORTED` again
  and runs one `localedef` per name missing from the archive (never locale-gen, which wipes the
  archive and remakes every turned-on locale), turning on each name's exact line in
  `/etc/locale.gen`. What it made before (`/var/lib/mars-locale/made`, the unit's
  `StateDirectory`) and nothing uses now is turned off and removed again; what the system had
  stays.
- Then core sets it through locale1 `SetLocale`, with the same password rules. Formats are LC_TIME,
  LC_NUMERIC, LC_MONETARY, LC_PAPER and LC_MEASUREMENT, always all sent: locale1 keeps every
  variable a call leaves out, and drops the ones equal to LANG by itself. It also adds `LANGUAGE`
  for a few languages, which programs heed before LANG, so a new language replaces that list. A new
  language changes the formats only while they followed it. With no LANG set, formats chosen
  alone become LANG too.
- Programs read the locale when they start. This session's is core's own environment, and the page
  offers to log out while that differs from what is chosen.
- Names, first weekday, date order and paper come from each locale's own source file
  (`/usr/share/i18n/locales/NAME`), which glibc always installs: iso-codes would be one more
  package for the same words, and `localeconv` only knows locales already made. Files `copy` whole
  sections from each other, so a missing one is followed.
- Mars's own words are English, so only the order of its dates follows the formats,
  and its times the 12/24-hour setting: `util::date_words` holds the patterns, and this module sets
  both before any module starts and after each change. Calendar, Inbox and Dictation follow the
  `region` topic to write their text again; what others published stays until they next write it.
  An extension is a process of its own: it follows `region` and passes `hours24` to
  `date_words::time_in` (Claude does), and its dates stay day first. It is one switch for the process because date words are written deep inside many modules,
  none of which has a reason to know the locale. `month_first` needs both `d_fmt` and `date_fmt`
  to agree: some locales put the month first in only one of them.
- The keyboard offered after a new language comes from xkb's `evdev.xml` (languages per layout),
  this country's layouts first. Japanese, Korean and Chinese get no offer: they need an input
  method, not a layout.

## Changes

- What needs polkit runs as one task (`region_setting`), so searches answer while it waits on a
  password or localedef; a second one meanwhile is `busy`. What settings.toml keeps (`hours24`,
  `week_start`, `city`) is saved only after that part succeeded, so a dismissed ask leaves it
  unsaved.
