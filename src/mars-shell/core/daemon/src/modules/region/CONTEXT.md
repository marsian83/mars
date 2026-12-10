# region

Settings > Date & Language (INTERFACE 3.25b). Facts the code can't show:

- Nothing at start talks to D-Bus. timedated is bus-activated and exits when idle, so reading
  it at start would start it on every login. The topic starts from files (`/etc/localtime`'s
  link, `/etc/locale.conf`, settings.toml) with `ntp` and `ntp_available` false; the page sends
  `region.read` when it is made, which starts timedated and fills them. No property watch:
  the page reads again each time it is made, and nothing else shows these.
- Time zone and network time go through timedate1 (`SetTimezone`, `SetNTP`) with
  `interactive` true and the call's interactive-auth flag (as locale1's), so polkit decides and mars-core's own agent draws the password ask.
  The stock policy (`org.freedesktop.timedate1.set-timezone`, `set-ntp`) is `auth_admin_keep`
  for active sessions: wheel is asked for its password once, then not again for about five
  minutes. A dismissed ask comes back as `AccessDenied` and the reply is `denied`.
- The UI's clocks follow a new zone by themselves: `Clock`'s timer is cancelled by any clock or
  zone change and calls `tzset` (ui/src/design/CONTEXT.md).
- A locale has to be made before it can be set, and making one is root's work with no system
  service, so it goes to `/usr/lib/mars/root/locale` over `/run/mars/locale.sock` (`mars-locale.socket`,
  wheel may connect, one connection at a time): one line "LANGUAGE FORMATS", one answer line,
  "ok" or the reason. The helper checks both names against `/usr/share/i18n/SUPPORTED` again
  and runs one `localedef` per name missing from the archive (never locale-gen, which wipes the
  archive and remakes every turned-on locale), turning on each name's exact line in
  `/etc/locale.gen`. What it made before (`/var/lib/mars-locale/made`, the unit's
  `StateDirectory`) and nothing uses now is turned off and removed again; what the system had
  stays.
- Then core sets it through locale1 `SetLocale` with interactive auth: polkit
  (`org.freedesktop.locale1.set-locale`, `auth_admin_keep`) asks through mars-core's agent, and
  a dismissed ask is `denied`. Formats are LC_TIME, LC_NUMERIC, LC_MONETARY, LC_PAPER and
  LC_MEASUREMENT, sent only when they differ from LANG; `formats` in the topic is LC_TIME (LANG
  when unset). Programs read the locale when they start: next sign-in.
- The polkit-gated part of `region.set` (time zone, network time, language and formats, in that
  order) runs as one task (`region_setting`), so `region.read`, `region.zones` and
  `region.locales` answer while it waits on localedef or a password; a second gated change
  meanwhile is `busy`. `hours24` is saved only after the gated part succeeded, so a dismissed
  ask leaves it unsaved; a change of `hours24` alone is saved at once. The reply goes out once
  the state shows what was applied. With no LANG set, formats chosen alone become LANG too.
- Locale names are read on `region.read`, not at start (start reads only the ids from
  `/etc/locale.conf`). They come from each locale's own source file (`/usr/share/i18n/locales/NAME`,
  LC_IDENTIFICATION `language` and `territory`), which glibc always installs; iso-codes would
  be one more package for the same words. A modifier (`@latin`) is added after the territory.
- `[clock] hours24` (default true) lives in settings.toml and is read only by this module; the
  bar and lock clocks read it from the topic (`Format.hours24`).
