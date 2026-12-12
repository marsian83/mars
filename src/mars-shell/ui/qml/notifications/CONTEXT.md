# qml/notifications

- Core keeps the history, which notes are toasts and for how long (`notify.toasts`: at most 3,
  their timers, held while the pointer is over a card, none while the center shows, Do Not
  Disturb). The ui draws and sends `notify.invoke|dismiss|clear|clear_group|copy_code|dnd|hold`.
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
  text. What is typed lives in the panel's one `ReplyDrafts`, by note id, not in the card: the
  center rebuilds its cards whenever the history changes, and a draft must also survive the toast
  moving to the center. A draft goes when the note shows `sent` or is dismissed; a `failed`
  note's text comes back in its row, so a Reply after a ui restart still has it.
- While a toast's field is open the toasts are held (`notify.hold`, as under the pointer) and the
  layer takes the keyboard on demand, asking for it at once with `takeKeyboard()`
  (`src/shell/CONTEXT.md`); it is keyboard-less again once no toast is being written in.
- The DND button sends `notify.dnd {on, from: "center"}`, so core asks there, not in a toast,
  whether Slack pauses too: `PauseAsk` opens under the header while `inbox.pause_ask` asks with
  `where: center` (followed while the center is in use). Each workspace starts on Pause (the
  user asked for quiet); "Not now" is the other pill, the toast's words, since "Leave"
  beside a workspace's name reads as leaving it. Done answers them all at once.

