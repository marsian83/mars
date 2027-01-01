# qml/notifications

- Core keeps the history, which notes are toasts and for how long (`notify.toasts`: at most 3,
  their timers, held while the pointer is over a card, none while the center shows or in a quiet
  time). The ui draws and sends `notify.invoke|dismiss|clear|clear_group|copy_code|dnd|hold`.
- A note's body is sanitised markup (b, i, u, a href) with `\n` line breaks, drawn as `<br>`
  (StyledText runs a `\n` into the line); a link opens through `spawn.cmd` with
  `xdg-open`. A card shows at most 3 actions plus a Copy button when core found a code.
- Toasts are their own keyboard-less layer so typing never stops for a toast. They come out
  under the logo, which opens the center: the top corner on the `bar` topic's `logo` side (left
  when absent). `atEnd` mirrors the anchor, the card's place in its room (the gap on the screen's
  side, the shadow's room on the inner one), the entrance origin and the swipe way; a changed
  `logo` re-anchors the shown layer in place. Only the cards take clicks (`setInputItems`); the room around them is for their shadows.
  The region is a snapshot: it is each toast's `Presence` (where the card settles, not the card
  as drawn mid-entrance, which is shrunk, lifted and inside a room still opening, so above the
  surface), taken again when a toast's room finishes opening or its card changes height.
  A toast comes in on `Presence` while the others make room (`Reveal`) and leaves on the shared
  exit before its room closes; a replaced note changes in place. One replaced while its
  toast is leaving gets a second toast with the same id, so `cache` keeps a note until the last
  toast with its id is gone.
- A toast swipes off toward the screen's edge only; a center row either way, and its room folds
  up after it.
- A card hidden under the pointer by its own x gets no leave event, so the toasts let go of the
  hold when the last one goes.
- A toast is 360 wide.
- Inline reply (core's `notify/CONTEXT.md` has the protocol): a note with `reply` gets a Reply
  button first; pressing it opens a `ReplyField` in that card, in a toast or the center. Enter
  sends (`notify.reply`), Shift+Enter is a new line, Escape puts the buttons back and drops the
  text. What is typed lives in the panel's one `ReplyDrafts`, by note id, not in the card: a
  draft must survive the toast moving to the center, whose card for that note already stands, so
  an open field follows the draft. A draft goes when the note shows `sent` or is dismissed; a `failed`
  note's text comes back in its row, so a Reply after a ui restart still has it.
- While a toast's field is open the toasts are held (`notify.hold`, as under the pointer) and the
  layer takes the keyboard on demand, asking for it at once with `takeKeyboard()`
  (`src/shell/CONTEXT.md`); it is keyboard-less again once no toast is being written in.
- The DND button sends `notify.dnd {on, from: "center"}`, so core asks there, not in a toast,
  whether Slack pauses too: `PauseAsk` opens under the header while `inbox.pause_ask` asks with
  `where: center` (followed while the center is in use). Each workspace starts on Pause (the
  user asked for quiet); "Not now" is the other pill, the toast's words, since "Leave"
  beside a workspace's name reads as leaving it. Done answers them all at once.

- The center's cards are kept by note id and its groups by group (`KeyedRows`), open or closed:
  making them all again for one new note held up the toast sliding in. After each change every group
  is laid out before the list is: Qt lays out the last changed one first, so with the oldest card gone
  from one group and the new one not yet counted in another, a list scrolled to its end was a card too
  short for a moment and moved.
- A replaced note keeps its card, so a swipe is for what the card said when it began (`Swipe.subject`:
  summary and body; a new time, or a number in them that counts on, is nothing new to read, else a
  download's card could never be swiped away): a replacement, or a failed `notify.dismiss`,
  brings the card back.
- A touchpad's scrolling goes to whatever is under the pointer at that moment, and cards move when a
  note arrives, is replaced or closes. So the first card swiped holds the swipe (`SwipeHold`): what the
  other cards get of it goes to that one, or nowhere once it is gone, until the fingers lift. Where the
  lift went to something that isn't a card, 1 s without a word from them ends it, or, once that card
  has stopped following, moving up or down, which is the next scroll. A mouse wheel has no part in this.
- A card's dots open its app's choices (`NoteChoices`: quiet for 1 hour, 8 hours or always, off, the
  settings page), shown on hover beside the close button. Mars's own notes have no `key`, so no dots.
  In the center it is the panel's one `Menu`; a toast's layer has no room and no keyboard for a menu, so
  its own is a `MenuLayer` under the button, and the toasts are held while it is open.
- Under the header: `QuietNow` while something other than Do Not Disturb keeps it quiet, and the one line
  for what came meanwhile (`notify`'s `missed`), which core clears as the center closes.
- While others see the screen a toast's row has no words to draw: core sends it stripped.

- The center ends with a row of shortcuts (`Shortcuts`): night light, screenshot, recording,
  clipboard history and Settings, for people who don't know the keys. The `bar` topic's
  `shortcuts` turns the row off (Settings > Bar & Panels). Each tip shows the action's own
  binding, read with `hypr.bindings` when the center opens, so a rebound key is the one shown.
  Screenshot, a new recording, the clipboard and Settings close the center first and act on
  `gone` (`closeThen`): the screenshot freezes the screen at once, and a center still fading
  out would be in the picture. Night light and stopping a recording keep it open.
- The flash (core's `accessibility.flash`) is one `FlashWash` that every screen's window only draws: a screen
  plugged in or out halfway makes the windows again, and each running its own wash would flash twice. It starts
  with the first window's first frame, since the windows are made for it and a time-based rise would pass unseen; `gone`
  ends it whatever happened. While the session is locked these windows aren't seen, so the lock screen draws the same wash itself.
