# qml/emoji

- Core searches and sections (`emoji.query` -> `emoji.results`), knows every emoji
  (`emoji.table`) and kaomoji, places the picker (`emoji.place`), types or copies the pick after
  the picker has gone (`emoji.type`, `emoji.copy`), counts uses and keeps tones. The ui draws the
  grid and keeps the selection.
- A cell's emoji is 25 px (`cellEmojiSize`, times `Tokens.emojiScale`); the picker keeps
  10 px from the screen's edge.
- The picker shows only once `emoji.place` has answered (`Popover.placing`); no answer within `appearWaitMs` and it opens in the middle.
- The table and kaomoji names stay subscribed for the slot's life, and the grid built last stays
  after close: a reopen whose results match what was shown (the usual "all" tab) only moves the
  selection and scroll back to the top, with no grid made again. A changed table or a picked tone builds it once more.
- A sticker cell shows the PNG named by `emoji.mixes/GLYPH`'s `path`; a cell drawn without one
  asks `emoji.sticker {id}` once per opening.
- The picker goes on the monitor `emoji.place` names, except in a dev
  ui pinned to its own output.
- The slot is warm and keeps its window. Once the window is kept, the picker opens itself once, nearly
  transparent, without the keyboard or clicks (`EmojiPrimer.priming`), so the glyph cache is filled, then closes.
  It stays primed until it has gone: dropping it before the close played the whole picker's leave
  on screen at every shell start.
  Its compositor blur stays off meanwhile: the blur ignores the card's opacity and would flash the
  panel's shape on every shell start.
- While `EmojiAsk.asking` (a button in the ui asked), a picked emoji is handed back after the
  picker has gone instead of typed; kaomoji and stickers end the ask with nothing, and so does
  any close.

