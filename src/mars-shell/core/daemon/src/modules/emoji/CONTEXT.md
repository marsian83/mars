# emoji

Facts the code can't show. Goldens in `core/goldens/emoji.jsonl` and `emoji_place.jsonl`,
recorded over the repo's real data files.

## Files

- `$MARS_PREFIX/share/mars/data/emoji.tsv` and `kaomoji.tsv` are installed from the repo; emoji.tsv is
  built by hand with `mars-emoji-data --build-data`. A `#` line in kaomoji.tsv is a comment.
- emoji.tsv is the whole list. Which emoji a machine can show is a fact about its emoji font,
  so fontconfig's `emoji` family (what apps resolve emoji to) is asked once at start: a font
  installed later counts from the next start. `fc-match` always names some face, falling back
  to a text font, so the family resolving proves nothing; fontconfig's own mark for an emoji
  font is the language `und-zsye`. A face without it (no emoji font installed): what can be
  drawn is unknown, the whole list is offered and logged as info. fontconfig not run or its
  answer unreadable, the font file unreadable or holding no font the shaper reads: the whole
  list, a warning. Otherwise only what the face draws is offered, toned variants only when it
  draws all of them. The goldens build their data straight from the file, so they don't depend
  on any font.
- Drawn means one glyph (one_glyph.rs): each emoji is shaped against the font file (harfrust,
  the shaper the ui draws with), so a joined emoji (ZWJ sequence, flag, toned hand) whose parts
  the font has but which it has no single glyph for is left out. A shaper hides the joiner,
  selectors and tag characters the font didn't use, or drops them when the font has no space
  glyph; then a subdivision flag the font lacks comes out as one plain black flag. Keeping the
  default ignorables makes each unused character a glyph of its own. A presentation selector
  (U+FE0E, U+FE0F) only asks for a style, and a font may leave it alone (a text font with a
  heart shapes heart + U+FE0F to two glyphs), so a glyph that is an unused selector doesn't
  count; with character clusters every unused character keeps its own cluster, the UTF-8
  offset of the character it came from (a monotone level gives a selector that a
  substitution stepped over the cluster of the glyph beside it, and a rainbow flag or a
  keycap would count as two glyphs). Glyph 0 is the font's "missing" glyph. A font's
  own placeholder for a sequence it doesn't know passes, being one glyph: the system's emoji
  font turns any unknown flag pair into one "unknown flag" glyph. Measured: the system's emoji
  font draws all 1,923 listed emoji whole; an older one 1,849, with 43 missing and 31 as
  several glyphs. Reading the 10 MB font takes about 5 ms and shaping the list about 6 ms, off
  the runtime threads; the font is dropped once the list is trimmed.
- fontconfig's index (`%{index}`) holds the face's place in a collection in its low 16 bits
  and a variable font's named instance in the high 16; only the face's place is passed on.
- What's remembered, `$XDG_STATE_HOME/mars/emoji.json`, is written by the Inbox and by core's
  `emoji.use` (a use counted, 20 kept per emoji, saved whole through a `.tmp`, one save after the
  other: a second one at once would share the `.tmp`, and the older state could land last); core reads it again whenever it changes (inotify on its folder). The folder
  is made if missing: a dev or test core's scratch state dir
  starts empty, so it sees no frecency unless one is copied there.
- The Emoji Kitchen list, `$XDG_CACHE_HOME/mars/emoji-kitchen-v2.tsv` (~11 MB; one line per
  emoji, `emoji TAB partner=path partner=path ...`). With no file, a core that may act runs
  `mars-emoji-data --update-kitchen` (the dotfiles' standalone script, on PATH; ~100 MB of JSON
  boiled down, renamed into place, which the folder watch sees) as the Kitchen tab opens, and
  says so meanwhile; an observing core, or a fetch that
  failed, says it couldn't get the list.
- Downloaded stickers go beside it in `emoji-kitchen/` named by
  their gstatic path with `/` as `_`.

## Rules

- The Kitchen list drops the U+FE0F variation selectors, so it is looked up with them removed.
- An older `emoji.json` has a `recent` list instead of `uses`: each counts as one use, a minute
  apart going back from now. Values that can't be read are skipped; a file that can't be
  read at all counts as nothing remembered (the golden marks those `raised`).
- Frecency halves every 3 days, and 20 uses per emoji are kept. `py::sum` is a
  compensated sum, so results are bit-equal to the goldens.
- Frequently Used sorts by frecency, then by the glyph, both descending.
- Search scores each term: a whole name word 0, a whole tag word 1, a name word's start 2, a
  tag word's start 3, anywhere 6, no match drops the emoji; plus the number of name words, so
  shorter names come first. The subgroup counts as tags.
- The composer's `:word` suggestions rank by that score less up to 4 for frecency, then the
  shorter name, then the data's order; 30 are offered. `_` in the word is a space.

## The mix flag (a decision)

`emoji.table` rows carry `mix`: whether the emoji has Kitchen mixes (the ⌃K hint). Core reads
only the list's first fields at start and when the file changes, not the 11 MB, so it knows
before the Kitchen tab has loaded the list and offers ⌃K only where it leads somewhere. With
no list, every emoji is offered.

## The Kitchen list in memory

Read whole only while the picker shows (the Kitchen tab, or someone following an
`emoji.mixes/GLYPH` topic) and dropped when the picker closes. One
that finishes loading after the picker closed is dropped at once, but the mixes topics followed
meanwhile still get their rows.

## Stickers

`emoji.sticker` downloads with `curl`, so core needs no TLS stack of its own, six at a time, into a `.tmp` beside the file that is renamed in when whole.
Only a sticker listed in an open `emoji.mixes` topic is fetched: the id goes into a URL and a
file name, so nothing else is accepted. curl dies with core (parent-death signal). It writes
and reaches the network, so it acts: observe mode refuses it. A test core may point the URL at
files with `MARS_CORE_KITCHEN_IMG` (a template with `{}` for the id).

## Where the picker opens (place.rs)

Hyprland is asked read-only `j/` queries: monitors, `marscaret` (from the mars-caret plugin;
an answer that isn't JSON means the plugin isn't there), activewindow, and cursorpos only when
no caret is known. The picker goes under the text caret (above it if there's no room below),
else under the pointer when it's over the focused window, else centred on that window; always
at least 10 px inside the screen and 8 px from the caret. The first emoji column sits 24 px in,
so the picker is shifted left by that to put it under the caret. `typed: false` (a click
asked) places from the pointer wherever it is and asks no caret. The answer's `origin` is the
point inside the picker nearest the caret or pointer, which it grows out of. Positions are cut
toward zero. There is no fallback to running `hyprctl` when the socket
fails (the same Hyprland answers both or neither). Hyprland is asked on a task of
its own so the module goes on meanwhile.

## Typing and copying (output.rs)

`emoji.type {text}` (sent once the picker has gone) first offers the text to the mars-caret
plugin on `$XDG_RUNTIME_DIR/mars-caret.sock`: write it, shut the write side, read one answer;
"ok" means it committed it into the focused field (2 s at most). Otherwise `wtype -- TEXT`, no
sooner than 110 ms after the ask (the leave
animation is the ui's, done before it asks). `emoji.copy {text}` is
`wl-copy --type text/plain`, the text on stdin. Both answer once done, from a task of their own.

`emoji.tone {glyph, tone}`: 1-5 kept in `emoji.json`, 0 forgets it.
`emoji.paste_sticker {id, copy?}`: the PNG (downloaded first if
needed) goes to `wl-copy --type image/png` on stdin, then, unless `copy`, Ctrl+V with wtype
110 ms after the ask. The ui sends it as the picker closes, so a sticker of the mixes topic
closed last still counts as listed.
