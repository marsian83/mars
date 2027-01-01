# qml/emoji

- Core searches and sections (`emoji.query` -> `emoji.results`), knows every emoji
  (`emoji.table`) and kaomoji, places the picker (`emoji.place`), types or copies the pick after
  the picker has gone (`emoji.type`, `emoji.copy`; opened again while it fades, the pick waits for
  the next close and goes first), counts uses and keeps tones. The ui draws the
  grid and keeps the selection.
- A cell's emoji is 25 px (`cellEmojiSize`, times `Tokens.emojiScale`); the picker keeps
  10 px from the screen's edge.
- The picker shows only once `emoji.place` has answered (`Popover.placing`); no answer within `appearWaitMs` and it opens in the middle.
- A new layer window is 1×1 until the compositor sizes it, so the picker keeps the spot it was
  given (`wantedSpot`) and fits that to each size. Fitting the last fitted spot instead left the
  first open of a session in the top left corner.
- The table and kaomoji names stay subscribed for the slot's life, and the grid built last stays
  after close: a reopen whose results match what was shown (the usual "all" tab) only moves the
  selection and scroll back to the top, with no grid made again. A changed table or a picked tone builds it once more.
- A sticker cell shows the PNG named by `emoji.mixes/GLYPH`'s `path`; a cell drawn without one
  asks `emoji.sticker {id}` once per opening.
- The picker goes on the monitor `emoji.place` names, except in a dev
  ui pinned to its own output.
- The slot is warm and keeps its window, from the first open on. Nothing opens it at login: a
  primed window (opened once unseen to fill the glyph cache) held about 30 MB from login in a
  session that never picks an emoji, for a faster first open only. The first open of a session
  pays the window and the glyph cache; every later one is warm.
- While `EmojiAsk.asking` (a button in the ui asked), a picked emoji is handed back after the
  picker has gone instead of typed; kaomoji and stickers end the ask with nothing, and so does
  any close.
- What is looked up by emoji or kaomoji (`EmojiTable`) is a `Map`, never an object. Qt keeps every
  property name in use in one hash table for the whole engine and steps over neighbours until it finds
  a name. Emoji hash close together, so 1,900 of them as names made one block of about 1,700, and names
  that landed in it (`done` and `value`, which every `for...of` step looks up) were slow to find
  everywhere in the shell.
