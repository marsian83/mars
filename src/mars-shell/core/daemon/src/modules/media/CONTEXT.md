# media: players, the track shown, lyrics

Facts the code can't show. Goldens: `core/goldens/media.jsonl`, `media_bar.jsonl` and
`media_listening.jsonl` (below).

## Scope

Built: every MPRIS player on the session bus, the one shown, its position, its lyrics, the
acting verbs (acting.rs), the wave (wave.rs), the hidden sources (streams.rs, hidden.rs), web
covers and their accent (cover/), and the panel's saved prefs (util/saved_prefs.rs). `media.lyrics_retry`
looks the song up again when its lookup found nothing (offline at the first ask); a miss is
cached a day, so it stays missing then.

Helper programs (cava, pw-record, curl) start through `child::helper`: stdin and stderr on
/dev/null, killed when dropped, and a parent-death signal, so none outlives core.

## The wave (wave.rs)

`media.wave` is cava's 5 band levels at 20 fps, each `(min(v, 1000) / 1000) ** 0.65`
(easing is drawing). cava runs while the lock screen shows, or the panel
shows something other than a hidden source, and the shown player plays, which is also when the ui follows the topic. Core doesn't learn when a stream topic gains or
loses subscribers (the hub tells modules only about topics with arguments), so "while
subscribed" is read from `ui.shown`. Its config is written to `mars-media-cava.conf` in the
runtime dir at each start. When it stops, one all-zero value is sent so a drawing sinks. A source
(cava, or the music wallpaper's listening) that fails or ends isn't started again until the wave
is next not wanted or wanted at the other pace.

## Music wallpaper (music_wallpaper.rs, beat.rs)

`media.music_wallpaper {on}` makes the desktop's wallpaper breathe with the music. It isn't
saved and isn't an acting verb (it changes nothing outside the shell): it is on for the player shown
when it was asked, and ends when that player stops, goes, or another is shown; a pause keeps it. Turning it on with nothing
playing is refused. `media.now.music_wallpaper` says whether it is on.

While it is on and the shown player plays, cava is off and core listens itself (capture.rs,
listening/): `pw-record` records the default sink's monitor as raw mono f32 at 48 kHz, and a
thread of its own (named `music-wallpaper`) runs the listener and publishes `media.wave` and a
`media.beat {strength}` (0.22..0.85) event on the `media.now` channel itself, through the hub's
sync calls, so a beat never waits on the watcher's D-Bus calls. The panel's wave shows the
listener's levels then (`** 0.65`, as cava's). A beat is an event, not a stream value: a
stream's last value comes back to a ui that subscribes again, and would kick the wallpaper once
more. cava's bars can't carry this: they are smoothed and coarse, and the listener needs single
FFT bins in the bass at 94 frames a second.

- **The listener** is the mock's "Sure beat", ported exactly: onsets from the song's own beat
  bands (adaptive whitening, log flux, weights learned from sharp, regular bands, calm peak
  picking), until an autocorrelation tempo and a phase-locked grid are sure (0.7); from then on
  each beat is sent 80 ms before it falls, so the spring peaks on it. Its order inside a frame
  is load-bearing (the odf uses the old weights; tempo learns before the grid follows), so
  `frame()` stays whole in `listening/mod.rs`. Quirks kept from the mock: `ac[MIN_LAG - 1]` is
  never computed, `ac[2L]` is 0 while the history is short, the grid's error wraps one way only,
  `next_beat == 0` means unset, the window and input are f32.
- **Timing:** pw-record writes its stdout in 4096-byte chunks (1024 samples, ~21 ms), whatever
  `--latency` asks, and asking for a small latency lowers the whole graph's quantum (every node
  wakes more), so none is asked. The thread polls its pipe with a timeout until the next grid
  beat's send time and runs `update` on every wake, as the mock did every frame. The audio clock
  maps onto the wall clock with an offset that falls at once and rises at most 2 ms a frame, so a
  stalled burst of audio never makes beats late (`clock_tests.rs`).
- **Ending:** dropping `Listening` closes its publishing gate (so nothing it hears is sent after
  the watcher's all-zero wave) and kills pw-record; the thread reads EOF and returns. A panic
  ends only the thread: either way its oneshot closes and the wave state is `Ended`. Bluetooth
  output plays 150-250 ms after the monitor hears it, so beats land early there.
- **Goldens:** `media_listening.jsonl` comes from the mock (`goldens.mjs` beside `listen.js`,
  kept outside the repo) over six made-up songs, generated again in `listening/songs.rs`: each
  beat's call, step, kind, time and strength, and the levels every 20 chunks, fed 480 samples at
  a time with `now` = audio time. The test checks the song's energy per second first, then every
  beat within 1e-6.

## Hidden sources (streams.rs, hidden.rs)

An app can play several sources behind one MPRIS endpoint (a browser's
tabs); each has its own output stream, named after what it plays. While the panel shows,
media follows the audio module's `audio.streams` topic (PipeWire's own registry: running app
streams, already event-driven); rows with a pid are kept, `detail` is the stream's media name and
`serial` its `object.serial`. Streams pair
with endpoints by process: GetConnectionUnixProcessID of the endpoint's bus name (a failure is
asked again after 30 s), and a stream's pid or one of its ancestors up to 16 steps
(`/proc/PID/stat`; Chromium plays from a helper process). /proc is read inline, as the
runtime files are: no disk behind it.

- `media.players` rows: each shown player followed by the sources of its app, then sources
  whose endpoint isn't shown; a source's row is `{id: "stream:SERIAL", identity: app, title,
  tab, active, hidden_of: endpoint}`.
- `media.pick {player: "stream:N"}` peeks at a source: `media.now` then
  describes it, `hidden: true`, nothing to control, no position or cover. The bar's fields
  (`player`, `status`, `bar_label`, `bar_tooltip`) stay the player's, because the peek was the
  panel's own and the bar stayed on a player. With no player at all, the first source shows.
  The peek ends when the panel closes, the source ends, or a player is picked.

## Covers (cover/)

- A web cover (`http(s)` art URL) is downloaded while the panel or the lock screen shows, once
  per URL per track: curl (no TLS crate in the offline
  registry, as the stickers), 8 s to connect, 30 s in all, 8 MiB at most (a cut-off image is
  not kept), into `<sha1 of URL>.part`, then renamed. A 404 on a YouTube
  `maxresdefault.jpg` tries `mqdefault.jpg` (older videos). Covers sit in `covers/`, kept to the
  newest 40 by mars-cleanup's `now-playing-covers` job. A test core downloads only URLs
  starting with `MARS_CORE_COVER_URLS` (none when unset); dev and live cores fetch any, into
  their own cache.
- `accent {dark, light}` is the cover's accent for both themes, on a blocking task, kept for
  the last 3 covers (a web cover by its file, a `file://` one by file and mtime: browsers reuse
  a name for the next track's art). A grey cover has none (null). Pillow's bicubic resize
  (fixed-point, the pass order it picks) and its median-cut quantizer (colours keyed by its
  pixel hash, its heap's tie order, nearest-colour remap) are ported, so PNG covers match the
  recorded accents exactly (`goldens/media_panel.jsonl`). JPEGs decode with zune-jpeg, not
  libjpeg-turbo: an 8-bit difference here and there; the goldens allow 8 per channel there.
  PNG and JPEG only; a cover in another format has no accent.
- `tint` (`#rrggbb`, with the accent) is the cover's mean colour over the same 48 px thumbnail,
  a grey cover's too: the lock screen's Now Bar tints its pill from it.

## Prefs (util/saved_prefs.rs)

The panel's prefs live in `$XDG_STATE_HOME/mars/media.json` (`lyrics_open`): each key there is `media.KEY` in `ui.prefs`. At start the file's keys fill in
what `ui.prefs` doesn't have yet; afterwards every change of a `media.*` pref is merged into the
file as it is on disk then.

## Acting (acting.rs)

- `media.control {cmd}` calls the shown player's MPRIS method (PlayPause, Play, Pause, Stop,
  Next, Previous). Next and previous within 0.7 s of
  the last skip are dropped (a touchpad scroll on the bar is a burst);
  `debounce: false` skips that (the OSD's keys, the panel's buttons).
- `media.seek {pos}` is SetPosition with the track's `mpris:trackid`; the clock then counts from there and isn't asked again for 2 s, because the
  player still reports the old spot for a moment.
- `media.pick {player}` makes a shown player the choice (written to `mars-media-player`).
- `media.shift {by}` moves the lyrics by 0.5 s per step, `media.mark_line {index}` makes that line
  the one sung now (the position read through the cuts, less
  the line's own time). The shift is rounded to hundredths, saved in `mars-media-offset.json`
  for the song, and told in `caption` ("Lyrics 0.5 s later", "Lyrics as timed") with
  `caption_seq` going up, so the ui shows it again even when the words repeat.

## Topics

- `media.now`: the player shown and its track. Its position is sent again only when it moved
  more than `POSITION_DRIFT_SECS` off what a reader counts on from `position_ts` and `rate`
  (a seek, a play or pause, a correction); otherwise the previous `position`/`position_ts`
  are sent unchanged, so readers don't jitter.
- `media.players`: the tabs. Two tabs of one app are told apart by what's on, clipped.
- `media.lyrics`: looked up at once while the panel (`media`) or the lock screen (`lock`)
  shows, and otherwise once a track has played for `PREFETCH_AFTER`, so the panel doesn't open on a wait. The wait skips tracks skipped through; a paused
  track isn't looked up until it plays or a surface shows. Line and word times are already in the
  player's clock (the shift and the non-music sections applied), so a reader compares them
  with the position plus `lead` alone.
- While the panel or the lock screen shows and something plays, the position is published each
  second; the player itself is asked at most every `SAMPLE_EVERY_SECS`.

## Runtime files

Runtime files live in `$XDG_RUNTIME_DIR` (live) or the core's own dir (dev, test):
`mars-media-player` (the choice; another process writing it switches the player shown, watched
with inotify), `mars-media-tracks.json` (art and length per track, which players forget),
`mars-media-clock.json` (the position clock), `mars-media-offset.json` (a shift set by hand).
Core is the only writer, so it always keeps the clock file.
Players reads and writes these small files inline on the module's task: the runtime dir is a
tmpfs, so they cost no disk wait. A cover found on publish is one stat and one touch, inline;
lyrics and their saved shift are read on the lyrics' blocking task.

Caches: `$XDG_CACHE_HOME/mars-media` (the scratch dir in dev and test): `lyrics/`,
`nonmusic/`, `autosync/` and `covers/` (named by the SHA-1 of their URL; a cover found is
touched, as mars-cleanup drops the least recently used). `lyrics/` and `nonmusic/` stay with
the shelf below, not mars-cleanup: its rule keeps the most played songs, which an
oldest-first sweep can't.

`lyrics/` and `nonmusic/` are kept by plays (shelf.rs, `plays.json`): each lookup counts a
play of its files, at most once per track length. Two tiers that never share a file: the
songs played at least twice, most played first (`FREQUENT_KEEP`), then the most recently
played of the rest (`RECENT_KEEP`); everything else is deleted. A file found without a record
(written before) counts one play at its mtime. The tiers are on disk, not in
memory: a hit costs a millisecond either way, and a disk cache survives a restart. Next tracks
aren't fetched ahead: Zen's MPRIS has no TrackList, so the next track isn't known.

## MPRIS (mpris.rs)

Players come from zbus. Only this is read: PlaybackStatus, Metadata, CanPlay, CanPause, CanGoNext,
CanGoPrevious, CanSeek, Position (asked, as it isn't announced), and the root Identity.
Methods are called only by the acting verbs.

- A player can hang and keep its name (a stopped browser). zbus waits forever unless the connection
  has a `method_timeout`, so this one does. Position and Identity are asked inside the module's own
  loop, so they get 1 s, and a player that let it pass isn't asked again for 10 s: its position is
  counted on and its name made from its bus name, until it answers.
  One that hung as it appeared is read once it sends a change.
- MPRIS values become JSON through `util::bus_json::json_of`, as every module's D-Bus
  values do.
- The signal match rules are added before the names are listed, so nothing slips between.
  NameOwnerChanged is matched with `arg0namespace` on MPRIS names only: without it every other
  client on the bus coming and going would wake the module.
- A PropertiesChanged that invalidates instead of sending values means the values weren't sent:
  the player's properties are asked again.
- playerctld is left out (`PROXY_PLAYERS`, as in mars-link): it repeats another player's identity
  and track under its own name, and D-Bus starts it as soon as anything calls that name.
- Identity: the player's own name ("Spotify", "Zen") without a leading "Mozilla ", else its
  bus name's first part capitalized.

Player order follows Playerctl's (players.rs):

- names are listed sorted (byte order) and each managed player is prepended, so the players
  run in reverse order of their names, and one that appears later comes first;
- a player's name is its bus name's part after `org.mpris.MediaPlayer2.` up to the first dot
  (`firefox` of `firefox.instance_1_23`); the instance is all of that part;
- with playerctld running Playerctl takes its order from it instead; ours stays the same.
  Players on the system bus, which Playerctl also lists, are left out.

## Which player is shown (players.rs)

The chosen one if it has something to show (a titled track, playing or paused), else the most
recently started, playing ones first; that one then becomes the choice and is written to the
file. Ties go to the first in order. A player that appears while
running and already plays is chosen; one found at start is not (the fallback picks it).

## The position clock (players.rs)

The special cases:

- a position asked for that drops below 0.5 s from more than 2 s into the track, or is exactly 0
  while playing, is a browser losing track, not a seek: the estimate is kept, marked lost, and
  checked again after `RECHECK_LOST_SECS`;
- Firefox and Zen cut `Position` to whole seconds; only their Seeked signal is exact. A report on
  a whole second therefore only holds the estimate within that second, or the lyrics run up to a
  second late. When the last count was already past that second, the player jumped back, and the
  report is taken as it is;
- a player that reports the same position for longer than `FROZEN_AFTER_SECS` while playing
  is counted on from when it last moved, its pauses left out (`rep_at` moves on by each pause).
  Core samples only while a surface follows, so the first reading after minutes of play can be
  the one at the pause: the count up to it is kept if the player says 0, which tells nothing;
- playing again within 2 s of the end after a pause is a replay from 0;
- a Seeked signal's position is always taken as it is, near 0 too. YouTube names the next song
  seconds before it plays, so the count starts early, and the Seeked near 0 at the real start is
  often the only correction: Zen then reports 0 and no length for the rest of the song.

The old shell dropped a Seeked near 0, counted pauses as played and fell back to 0 when a stuck
player stopped, so the goldens' player runs differ there: goldens.rs names each step and player.

## Lyrics (lyrics.rs)

Lyrics are cached as JSON, and the goldens compare them:
`{"synced": [[t, line]...], "words": [[[t, d, word]...] | null ...]?, "duration": n}` or
`{"plain": [line...]}`. The cached file names their `source` beside them; where that is missing
(an older file) or unknown it is told by `words`, which only NetEase's lines have. LRCLIB gives lines (sometimes timed); NetEase gives each word's
timing where it has the song. A NetEase line whose words all last the same is spread evenly:
a guess, not the singing; a song with more than a quarter of such lines is taken as lines only.

Lyrics with a line later than their own song's end are mistimed and never shown synced, cached
ones included (LRCLIB has songs whose every entry shares one bad timing). The next LRCLIB entry
that holds together is taken; with none, or none synced at all, NetEase's lines if its version
fits the track's length, and otherwise the words stay as plain text. While offline, a mistimed
cached answer shows its words as plain text. Wrong times that fit in the
song aren't noticed.

A failed lookup (offline, an HTTP error, an answer of another shape) is not cached, so it is asked again next time; a miss is
cached and retried after a day. Network goes only through `util::http::Http`.

## SponsorBlock (sponsor.rs)

A YouTube music video's non-music sections: SponsorBlock's `music_offtopic` segments, else its
intro/outro/self-promotion/sponsor ones, sorted and merged. Asked by the first 4 hex digits of
the video id's SHA-256 (the categories written as a JSON list, then
urlencoded). Cached 6 h; a 404 means "nothing for this prefix" and is cached, an error isn't.
Every time is a float.

Lyrics are read through the cuts (`to_video`) unless they're timed to the video itself
(`timed_to_video`): a line sung more than 0.5 s inside any cut
means they're timed to the music, as no one syncs singing over a skit.

## HTTP (http.rs)

The module's way to lyrics and SponsorBlock (INTERFACE 7): `MARS_CORE_HTTP_REPLAY=DIR` replays
recorded answers, one file per URL (`<sha1 of the URL>.json`: `{url, status, body}`), recorded
(`daemon/tests/fixtures/http`); a URL not recorded is offline. Without it
the live `Curl` client runs `curl` (8 s connect, 30 s total, 8 MB, agent `mars-media/1.0`) on the
blocking task; any status but 200 is `Status`, a failed run is `Offline`. Covers, map tiles, place
search, stickers, VPN look-ups and calendar downloads go through the same `util::http::Request`.

## Text (text.rs, unicode.rs)

Regular expressions with one change: `\w` (letters and digits as
`str.isalnum` sees them, and `_`) is written `[\p{L}\p{N}_]`, because the regex crate's `\w`
also takes combining marks (the vowel signs of Hindi titles). `\b` still uses the crate's
notion; the two differ only where a combining mark touches one of the ASCII words matched.

`unicode.tsv` (written by `goldens/make_unicode.py` from Python's unicodedata) gives
`str.isalnum()`, `str.casefold()` and NFKD: Rust's `is_alphanumeric` also takes combining vowel
signs that Python's `isalnum` doesn't, and Rust has no casefold or NFKD; titles are often
non-Latin. NFKD is applied character by character, without the
canonical reordering of combining marks: its one caller (`vocabulary`) keeps only alphanumeric
characters afterwards, and no mark is alphanumeric, so the order never shows.

A browser's `xesam:title` is the page's own text and can hold line breaks (a post on X is its
whole text). A track's names and an audio stream's name are both made one line where they are
read: each is compared with the other to tell which player a stream belongs to (hidden.rs).

## Topic values (view.rs)

`tooltip` is the upload's own title when it was cleaned for display;
`bar_tooltip` is the track's own title, "artist · album" and the
player's name, each line only if there's something to say. A local cover is a `file://` that
exists or a web cover downloaded before.
Nulls never reach the wire (merge patches drop them): `accent` without a cover is `{}`.
