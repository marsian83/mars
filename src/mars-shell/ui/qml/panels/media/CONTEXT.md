# panels/media: Now Playing

The lock screen's Now Bar is `qml/lock` and `design/NowBar*`, not this panel.
Core's side: `core/INTERFACE.md` 3.13 and `core/daemon/src/modules/media/CONTEXT.md`.

`Media` is the popover (opening, keys, Detach); `MediaCard` is the card and what it shows, so
the Settings preview shows the same card. `following` gates the topics only an open panel needs.

## What comes from where

- `media.now` drives everything; the bar follows it too, so the panel's first frame already has
  the track. `media.players`, `media.lyrics` and `media.wave` are followed only while open: core
  looks lyrics up only while `media` is in `ui.shown`.
- The position is counted on in the ui (`PlayClock`) from `position` + `position_ts` (wall-clock
  ms) at `rate`, as INTERFACE 3.13 says. Core resends it only on a real change, so the playhead
  runs on one linear `NumberAnimation` from there (`mediaClockRunSecs` at most): a clock, not a
  motion, so it has no easing, and no JS runs per frame. Qt's threaded render loop steps animations one vsync per
  frame drawn, not by the wall clock, so dropped frames leave the run behind the song (the lyrics
  fell out of sync until the panel was reopened): every `mediaClockAnchorMs` while playing, the
  run restarts from `position_ts` again. Times, the seek fill, the current lyric line and the sung
  words all read that one `position`.
- A browser can play a song without ever sending its length (Zen after YouTube moves to the next
  song, with a position stuck at 0, which core counts on from). The position still runs then
  (`counted`), so the lyrics follow; only the seek line and seeking need the length (`known`),
  so a lyric line is clickable only with `canSeek`.
- A seek (arrows, a lyric line) shows at once, is sent after `mediaSeekSettleMs` of quiet (a burst
  of arrow presses sends one seek), and the player's own position is ignored for
  `mediaSeekHoldMs` after: players report the old spot for a moment. A drag
  moves only the dot, the times and the lyrics, and seeks once on release. A refused seek (the dev
  core's observe mode) springs back to core's position when the hold ends.
- Lyric times are already in the player's clock (core applies the shift and the non-music cuts),
  so the ui compares them with the position plus `lead` and nothing else. A line changes when the
  position crosses the next line's time or falls before the current one's; only then is the line
  looked up again (binary search).
- The commands are core's acting verbs (`media/acting.rs`), refused by a dev core. Transport
  buttons send `media.control {cmd, debounce: false}` (the panel's skips are deliberate; only
  the bar's wheel is debounced), seeks `media.seek {pos}`, tabs `media.pick {player}`.
  The panel never sends `media.lyrics_retry`.
- `[` / `]` send `media.shift {by: -1 | 1}`: steps, not seconds; the step is
  core's. A right click on a line sends `media.mark_line {index}`. Core answers with new line
  times and a `caption` / `caption_seq`; a new `caption_seq` shows the caption in the corner for
  `lyricsNoteMs`.
- Whether the lyrics are open is the pref `media.lyrics_open` (`ui.pref.set`). They show only while the song has lyrics.
- The button at the transport's left turns the music wallpaper on and off
  (`media.music_wallpaper`, core's media CONTEXT.md). It works only when the wallpaper has a depth
  map and Reduce motion is off, as the wallpaper moves only then. Turning it on shows the power
  note under the transport (about the battery when `power.battery.present`, about power use otherwise) (`InlineConfirm`) until "Don't show again" sets the pref
  `media.music_wallpaper_note_hidden`.
- `media.now.hidden` is a source a browser plays beyond what its player describes:
  shown with the transport greyed, no seek line and no lyrics, the backdrop still flowing.

## Look

- The card is 360 wide (other panels 340), hangs centred under the bar's media title and grows
  out of it; it can be dragged off the bar (`Detach`), and then its bottom edge stays put so the
  lyrics open upward. Off the bar with nothing playing for `mediaIdleOffBarMs` (10 s), it closes,
  which flies it home to the bar; a track starting in that time keeps it.
- "Nothing playing" and a track crossfade (`Fade`) while the card takes the other page's height
  on `FIT` (the card's own fit, design/surfaces/CONTEXT.md "Cards fit their content"). Lyrics opening keeps its own slide, and the card follows it.
- The cover settles to `mediaArtPaused` while paused, its shadow lowers with it.
- The play glyph pops when it changes; the skip glyphs dart the way they point.
- Lyrics: the current line ~40% down the view, gliding there; the user's own scroll holds the glide
  off for `lyricsFreeMs`. Lines fade from 0.28 (to come) and 0.42 (sung) to full on `GLIDE`.
  The lyrics' Flickable clips: the fade layer only hides the lines scrolled out of the view, and
  unclipped they still took presses over the title and the space beside it, so a press there
  jumped to a line and the card couldn't be dragged off the bar (Qt bounds hit tests by `clip`).
- Word by word (NetEase timings only; LRCLIB lines light as a whole): each word fills with light
  from its left across a 22 px soft edge as it is sung, rises 1.5 px and stays up until the line
  ends, and a word held a second or more glows and swells while it lasts. The timings are core's,
  never guessed here.

## Cover and wave

- The cover wash is a shader on a 64 px copy (`CoverWash`); the live blur over the moving
  copies is kept (`CoverBackdrop`): left out, the backdrop shows blotches with edges.
- The wave eases its bands on `Feels.voice` (attack 0.025 s, release 0.22 s).
