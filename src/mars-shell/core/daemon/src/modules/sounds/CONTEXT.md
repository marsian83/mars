# sounds (INTERFACE 3.1c)

System sounds for the shell's events and for GTK apps. The catalog is tracked data, one file
per theme in the repo's `theme/sounds/`, installed as `$MARS_PREFIX/share/mars/theme/sounds/`
(found as theme/schemes are). The choice is `[sounds]` in settings.toml (theme/settings_file.rs owns the
file). Other modules ask for a sound with `sounds.play {event}` (a note's own file:
`{file}`); scripts with the front door's `send sounds play EVENT`.

## Two volumes

Every event belongs to one of two groups, a column of the event table: Notifications (`message`,
`message-new-instant`, `dialog-warning`, `dialog-error`, `phone-incoming-call`,
`alarm-clock-elapsed`) and System (every other event, Keys and Clicks too). Each group has its own
volume, used by every play and preview of its events; a note's own file (`{file}`) plays at the
Notifications volume, and clicks is told the System volume. In settings.toml `[sounds] volume` is the Notifications volume (the one
volume before the split) and
`system_volume` the System one. Missing, they are 0.7 and 0.3: a file without `system_volume`
plays System at 0.3, whatever `volume` says.

## Variants of key and click packs

A pack keeps its one `[sounds]` entry (the main cut) and may add `[variants."x-mars-key"]` (roles
`press` and `release` as lists, `space`, `enter`, `backspace` as one cut each) or
`[variants."x-mars-click"]` (`press`, `release`, `right`). A cut is a path or `{path, start_ms,
length_ms}` (both times or neither). `press` must have a cut, else the whole file is skipped with
a warning, as a broken `[sounds]` is. Other keys, roles that don't belong to the event and
variants of other events are ignored, so the format can grow without breaking a deployed core.

## The freedesktop sound theme spec, as GTK reads it

- A theme is a folder under `$XDG_DATA_HOME/sounds` or `$XDG_DATA_DIRS/sounds` with an
  `index.theme`; a name not found in the theme is looked up in its `Inherits`, and finally in
  `freedesktop`. The applied `mars` folder inherits `mars-belen` (the Mars theme, below), so it
  holds only the sounds that don't come from the Mars theme: a folder that is missing or empty
  still sounds like Mars. GTK's last step to `freedesktop` can't be turned off, so an event the
  Mars theme leaves quiet on purpose can still sound in a GTK app.
- The lookup tries the extensions `.disabled`, `.oga`, `.ogg`, `.wav` only. A cut piece and any
  file in another format (an mp3) is written as Ogg Vorbis (`.oga`) by ffmpeg.

## Cutting pieces out of sprites

- A key's click has ~3 ms of lead, so a cut must land on the millisecond. Seeking on the input
  lands up to ~10 ms off in these Ogg sprites, and so does `atrim` alone: ffmpeg takes Ogg frame
  timestamps from coarse page granules. Renumbering the samples first (`asetpts=N/SR/TB`, then
  `atrim`, then `asetpts=PTS-STARTPTS`) is exact (a 72 ms cut measured 72.00 ms, 0 ms off).
- A cut's source key (below) includes the name of the cutting recipe, so cuts made by an older
  recipe count as a different source and are cut again.
- Every piece taken from one URL comes from one download and one ffmpeg run (`asplit` into one
  output per piece): a key pack is ~19 pieces of one 2 MB sprite, and decoding the sprite once per
  piece cost ~0.2 s of CPU each.
- GTK on Wayland takes the theme name and `event-sounds` from the settings portal, which
  answers `org.gnome.desktop.sound` from the gtk backend, i.e. gsettings (seen 2026-11-18);
  setup.sh sets both, and `gtk-3.0`/`gtk-4.0` settings.ini say the same.

## Files

- `~/.local/share/sounds/mars/`: a real folder. `~/.local/share` is real and nothing in the
  repo provides `.local/share/sounds`, so stow never folds it (only `~/.local/share/mars` is a
  link into the repo, where nothing may be written).
- `stereo/<event>.<ext>` per event whose sound comes from a download (or a symlink, for an
  installed theme other than the Mars theme). For Keys and Clicks this is the pack's main cut, which
  is what GTK and a core that doesn't know variants play.
- `variants/<event>/<role>-<n>.<ext>` per downloaded cut of a key or click pack's variants
  (`press-0`, `release-3`, `space-0`, ...), outside `stereo/` so GTK never sees them. Cuts from
  an installed theme are played where they are.
- `sources.json` says which source each file came from (sha1 of URL and cut): events at the top,
  cuts under `"variants": {event: {"press-0": {key, file}}}` (an older core ignores that key).
  A restart or an unchanged sound fetches nothing.
- A change downloads into hidden `.incoming` files first, then writes settings.toml (the
  point of no return), then moves them in place and deletes every other file in `stereo/` and
  `variants/` (a folder of an event no longer in use goes whole). A failed download or settings
  write changes nothing on disk. Changes run one at a time, so their `.incoming` names can't
  meet; previews use `incoming-<serial>` in their own folder.
- `bytes` in the state counts `stereo/` and `variants/`.

## Refusing what isn't a sound

- raw.githubusercontent.com serves a git symlink (tree mode 120000) as its target path in text,
  with status 200 (Borealis `stereo/message.ogg` was 25 bytes, `./message-new-instant.ogg`).
  So every fetched file, applied or previewed, must decode with ffmpeg to a nonzero duration
  (`-f null -progress`, `out_time_us` > 0); else the fetch fails with "<theme>: <event> isn't a
  sound file", and nothing from it is installed or cached.
- Before each change (start, catalog edit, a pick) the files already placed are checked for an
  Ogg, FLAC or RIFF/WAVE header, and one without is fetched again. A header read, not a decode:
  ~30 placed files at ~35 ms of ffmpeg each would cost about a second of CPU at every start.
  Every file in the folder was decoded once when it was fetched (or written by ffmpeg), so a
  wrong header is the only failure left to catch.
- A downloaded sound that isn't on disk when its event should sound (for Keys and Clicks: when
  clicks is told) makes core fetch what is missing; that one sound is skipped. Nothing watches the
  folder. This happens at most once in 10 minutes: offline, or with one file that can't be fetched
  (which fails the whole change), every notification would download the theme again.
- While the catalog is empty (`theme/sounds` missing or unreadable) no change is applied, one
  already waiting included: every sound would look unused, and the clean-up would delete them all.
  `sounds.theme` and `sounds.pick` answer `unavailable`.
- A theme or pick that is no longer in the catalog (removed, or its file is broken) keeps the sounds
  it gave: they stay on disk, play, and preview as that theme, until another theme or pick takes
  their event. So each download in `sources.json` also says its `theme`, `url` and, for a cut,
  `start_ms` and `length_ms`: a kept sound is an ordinary download whose source comes from there
  instead of the catalog, so one that is lost or damaged is fetched again from the same commit. A
  list from before these keys says nothing about the theme, so its sounds aren't kept; the first
  start with a catalog adds them. An event its theme never had a sound for falls back as ever.
- Only a core that may act writes the folder. A dev core reads the user's folder (XDG_DATA_HOME
  isn't moved for dev) and plays what is placed there; previews go to its own scratch cache.
- Previews: `$XDG_CACHE_HOME/mars/sounds/preview/<key>.<ext>`, a hit is touched, and
  mars-cleanup's job `sound-previews` bounds the folder.

## GitHub

Files come from `raw.githubusercontent.com/REPO/COMMIT/PATH`, pinned to a commit so a file
never changes or vanishes under us. Raw files have no request limit; the GitHub API allows 60
requests an hour per address, so nothing here calls it at run time.

## Playing

A `pw-play --media-role Notification --properties '{ state.restore-props = false
mars.system-sound = true }' --volume V FILE` child per sound: decoding and the PipeWire stream live in a process that exits, so core
loads no audio library, and the Notification role lets the session manager treat alerts as
alerts. Without `state.restore-props = false`, WirePlumber's restore-stream gives the stream a
stored volume, which overrode or lagged `--volume`; with it the stream has exactly V
(checked with pw-dump: Props volume V, channel volumes 1.0). `mars.system-sound`
(`SYSTEM_SOUND_PROPERTY`; clicks' ALSA stream gets it from `mars-core.conf`) keeps our streams out
of the Sound panel's Apps: they belong to the two volumes. Children are reaped by the
module's tasks; at most four play at once. The same event within 150 ms is dropped (a held
volume key). A new preview stops the one playing.

A ring (`sounds.ring {event}`: the Inbox's incoming call, the launcher's timers and alarms) is
one copy of the event's sound played over and over until `sounds.ring {event, stop: true}` stops
it, which kills the copy playing; rings of different events don't stop each other. The next copy starts
when the last one ended, and no sooner than 2.7 s after it started: a theme's ring may be a short
chirp or a whole cadence with its own silence at the end (Mars · Belén's is 7.2 s), and a caller
that replays it on a timer of its own overlaps the long ones. Asking again for the event that
rings changes nothing. A ring nobody stops ends after 2 minutes, longer than any network lets a
call ring, so a caller that dies never leaves the laptop ringing.

A preview of Keys or Clicks from a pack with variants plays a burst instead of one cut: eight keys
typed (`lets go`, the space and the final Enter on their own cuts) or four clicks (one of them
right), each released, 110-170 ms apart for keys and 220-320 ms for clicks. The clicks module
renders it (its own mapping, variation and mixer, `clicks::burst_wav`) into
`<sha1 of the pack's cuts>.wav` in the preview cache; the cuts come from the applied folder when
that pack is the one in use (where every pack's files have the same names, so they aren't what is
hashed), else they are fetched into the preview cache like any preview.

## The Mars theme

- `mars-belen` (Mars · Belén) is Mars's own theme and the default: every event without a sound
  of its own falls back to it. Its sounds live in their own repo (`shipped_from` at
  `shipped_commit` in its catalog file) and are installed, not downloaded on apply: in
  `/usr/share/sounds/mars-belen`, by the mars-desktop package (mars-packages' `tools/sounds`)
  or, from a checkout, by `root/apply.sh`, both checking each file against
  `theme/sounds/mars-belen.sha256`. A new machine has them with no network.
- It has no sound for unplugging power or for connecting or removing a device, on purpose: under
  a theme without them too, those events are quiet.
- A new sound for it is a new commit in its repo: `shipped_commit` and the sums file change
  together.

## Choosing

- An event follows its pick, else the chosen theme, else the Mars theme, else is silent; a theme
  without `battery-low` warns with its own `dialog-warning`. `desktop-login`, `x-mars-key` and
  `x-mars-click` play nothing unless picked, whatever the theme has.
- `sounds.theme` clears the pick of every event that follows the theme, so the whole theme is
  heard; Login, Keys and Clicks keep theirs (a pick is the only thing that turns them on). Picks
  are made after the theme, never kept across a change of it.
- `defaults` in the state is what each event would play without its pick.
- The event table (`events.rs`) is the one list of events: `sounds.catalog` publishes each
  row's label, kind ("alert" or "typing": the page's two sections, and a theme whose only events
  are typing ones is a key or click pack, not a theme card) and `follows_theme` (false for the
  three above: their row offers no "Default").

## Clicks

`clicks.set {key, click, volume}` is told at start and whenever a file, its source or the System
volume changes. `key` and `click` are null or a set of cuts, `{"press": [path], "release": [path],
"space"|"enter"|"backspace"|"right": path}` (`clicks::Cuts`, absent = none): the pack's placed
variants when every one of them is on disk, else `{"press": [main file]}`. A tell to a missing module, or to one whose supervisor hasn't
marked it running yet, is dropped without a word, so each side speaks when it starts: sounds
tells clicks, and clicks sends `sounds.clicks_started`, which makes sounds tell it again. Either
module can restart on its own and the later one to start brings the other up to date.

## Login and USB

- The login sound plays once per login: the mark is `login-sound` in core's dir
  (`$XDG_RUNTIME_DIR/mars` in the live profile), so a core restart doesn't replay it.
- USB devices: the kernel's uevents (group 1), `usb_device` add and remove only (each interface
  has its own). One sound per second, so a hub with several devices gives one. None in the 10 s
  after the module starts or the machine wakes: a wake is seen as `CLOCK_BOOTTIME −
  CLOCK_MONOTONIC` growing, checked on each USB burst and each change of the `session` topic,
  whichever comes first (logind's resume signal can arrive after the devices re-enumerate).
