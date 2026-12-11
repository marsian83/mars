# Media control (`media/`)

Answers the tablet's "Multimedia control" screen from the laptop's
`org.mpris.MediaPlayer2.*` players on the session bus. Protocol facts, taken from the app's
`plugins/mpris/MprisPlugin.kt`:

- `mars.mpris.request` fields: `requestPlayerList`, `player` + `requestNowPlaying` /
  `requestVolume` (both get the same full status), `action` (Play, Pause, PlayPause, Next,
  Previous, Stop), `Seek` (relative, **microseconds**), `SetPosition` (absolute, **milliseconds**),
  `setVolume` (0-100), `setLoopStatus`, `setShuffle`, `albumArtUrl` (asks for the art, below).
- `mars.mpris` carries `playerList` (+ `supportAlbumArtPayload`, true) or one player's
  status: title, artist (artists joined), album, `isPlaying`, `can*`, `pos` and `length` in ms
  (`length` -1 when unknown), `volume` (-1 when the player has none, which greys the slider),
  `albumArtUrl` (always sent, "" for none: the app keeps the last value of a missing field),
  `loopStatus` / `shuffle` only when the player has them, `url` only if http(s).
- Album art (`art.rs`): an http(s) `mpris:artUrl` is passed on and the tablet fetches it itself.
  A `file://` one (browsers, mpv: a temporary file) is passed on with `#mtime-size` added, so a
  file rewritten in place is a new URL to the app's cache; other schemes become "". The app asks
  for a file URL with `player` + `albumArtUrl`, and gets `transferringAlbumArt: true`,
  `albumArtUrl` and `albumArt`: the file in base64 inline, since the link has no payloads. Only
  the URL that player shows now is read, only up to 4 MiB, and only PNG, JPEG, GIF or WebP.
- Player names are the MPRIS `Identity`; two with the same identity get " (2)" in bus name order.
  The app keys everything on that string, so a list change looks like removal plus addition.
  `playerctld` is left out: it mirrors another player under the same identity.
- A device is pushed updates for the players it asked about, and the list on every change, once it
  has sent any request (the app asks for the list as soon as the plugin loads). Only linked devices.
- Position never signals `PropertiesChanged`; the app extrapolates from `pos` and `isPlaying`, so
  only `Seeked` and property changes trigger a push, coalesced over 100 ms.
- `SetPosition` needs the track's `mpris:trackid` (object path, some players send a string); with
  none, the daemon seeks by the difference to `Position` instead.
- Each request runs in its own task with a 3 s limit per player call, so a hung player stalls
  nothing else. Titles and the like are never logged above debug.
