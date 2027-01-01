# inbox/chat: one open conversation

The QML module is
flat (one `Mars` namespace), so files here are named `Thread*`, `Message*`, `Compose*` and the
like, apart from the window's `Chat*` and `Inbox*`. Folders: `thread/` (the view, its list,
details, find, replies, the photo viewer), `messages/` (one message and its cards), `compose/`
(writing, attaching, forms), `mail/` (a mail's card and drafts).

## Contract with the inbox window and the peek

`ChatView { service; chatId }` shows `inbox.thread/SERVICE/CHAT` and `inbox.chat/SERVICE/CHAT`.
An empty `chatId` shows nothing and follows no topic.

- `narrow: bool` (false): the peek's thread: 240 px pictures, no attach
  button, and a photo or video clicked emits `photoPicked(messageId)` instead of opening the
  viewer (the peek hands it to the window).
- `viewerHost: Item` (null): what the photo viewer covers, the window's content (it covers the whole window).
  Null: the ChatView itself. The viewer is laid over it as its sibling
  (so it can be drawn blurred behind the viewer: `BlurredCover.behind`) and
  hidden under it once the viewer is in (the window is see-through).
- `listHeld: bool` (false): the message list stays unbuilt until the viewer covers or closes,
  then ChatView sets it back. The window sets it before switching to a chat it opens straight
  onto a photo: the list's rows and the viewer are built on the one UI thread, and together they
  froze the peek's close for ~300 ms; the list is hidden under the viewer anyway.
- `appBar`, `appFooter: Component` (null): what an app puts over the messages (a forum's topics)
  and in the composer's place (a channel you can't write in: its Mute). A forum topic's messages alone are core's to give (a topic of the thread topic).
- `about: string` (read only): the line under the chat's name in the head ("typing…", "online",
  "last seen 21:40").
- `drafts: var` (read only): `{"SERVICE/CHAT": text}`, what was left written in each chat, for the
  list's "Draft:" lines (shared with the chat list).
- `closed()`: Escape reached the conversation with nothing left to step back from.
- `chatPicked(service, chatId)`: a name in a message, a contact card's Message, or a member in
  the details was clicked, or the chat state's `moved_to` names the chat this one is kept
  under: the host opens that chat.
- `photoPicked(messageId)`: narrow only, see above.
- `messagePicked(service, chatId, messageId, ts)`: a row of a listed-elsewhere chat (Threads,
  Activity) that opens in its own chat: the host opens that chat, then calls `seek`.
- Functions: `focusField()`, `openFind()` (Ctrl+F), `stepBack(): bool` (Escape: the details, a
  search, a reply, an edit, a recording, a held file, the poll or place form; false if none),
  `seek(messageId, ts)` (go to a message, loaded or not: starred, pinned),
  `toggleDetails()` (the head's name or picture), `view(messageId)` (the viewer at a message once
  the conversation has it: the window opened from the peek).
- `StarredPage {}` (every service's starred messages; `load()` asks again) emits
  `picked(service, chatId, messageId, ts)`; the host opens the chat, then calls `seek`.

## What the view keeps itself

- A mouse drag selects a message's words (`ReadText`) and never scrolls the thread; the wheel,
  touchpad and touchscreen do.
- Sizes (`MessageRoom`, as `ChatView.room`): words widen by Text size x zoom, so a line keeps about
  as many characters; pictures and faces by zoom alone, since Text size leaves pictures be. Growth
  stops where a row's Reply, React and More no longer fit beside the bubble, and nothing is ever
  wider than 85% of the thread. A tall picture shrinks both ways rather than crop.
- A zoom keeps the top message in view (or the end, when stuck to it) in place within the same
  frame, as older messages arriving do.
- Scrolling: stuck to the end while at it (within `messageNearBottom`). Only a scroll on purpose
  (the touchpad, the wheel, a drag, the glide down) decides that: the ListView moves `contentY`
  itself whenever rows above change height, and those moves must not unstick it. Sending sticks
  it again. Older pages are asked with `inbox.more` within a screen of the top or once a coast is
  headed there (Elastic's `reach`), and again when the service brings more (`olderOffered`): a
  list at its top or shorter than the view doesn't move, so nothing else would ask. The same list
  does the landing on the unread line, the way back down and its count of new messages arrived
  while scrolled up, and going to a message (`ThreadSeeker`): one not loaded has the
  service list what is around it (`inbox.go_to`), after which the list may end before the chat does
  (`newerBeyond`: never stuck to that end, newer pages asked near it, the way down opens the newest
  again). Among replies, and for the newest mention, older pages are loaded until it is there, at
  most `messageSeekPages`, waiting `messageSeekWaitMs` when the pages kept here run out and giving up when
  one fails (`older_failed`). The end it sticks to waits while the list moves on purpose and follows once it stops.
- A ListView keeps what is in view still only for rows that go in above the first row in view;
  rows that go in at that row's index are laid out in view and push it down (QQuickListView's
  applyInsertionChange). An older page arrives so whenever the list reached its top first, so the
  list holds the first message in view (by id: day lines are renumbered with each page) and puts
  it back where it was, in the window's `afterAnimating`: after
  the frame's layout has the rows and before it is drawn. A `callLater` could come after a frame
  drawn with the rows pushed down. The move goes through `Elastic.moveKeepingSpeed`, so a coast
  goes on through it.
- A mail chat keeps every row made (`mailKeepRows` of cache). A ListView guesses the height of
  rows it hasn't made from the average of those it has; one open mail is screens tall and the
  day rows draw nothing, so with the rows above out of the cache the guess made the list about
  three times too tall and the scroll thumb jumped and changed length as they came back.
- `inbox.attend {attended, bottom}` is sent whenever the window's activity or "at the end"
  changes: core marks read and keeps the daemon's Viewing heartbeat from those two inputs.
- A poll's choice shows at once and is sent; core's next row puts the
  counts back if it failed. Its voters' faces (`voter_faces`) are only for WhatsApp: Telegram
  tells who voted as a few faces for the whole poll, never per option, so its options show
  only counts.
- Drafts live here (`Composer.drafts`) for as long as the view lives.
- A message's quote (`quoted`) goes to the message it answers when clicked, if the row has its
  `quoted_id`: `seek(quoted_id, 0)`, the found one flashed.
- Up and Down on the first or last line walk back through what was sent: this session's sends first (any chat), then your own messages in this thread. Kept only for the view's life.
- Voice notes and the viewer's videos play here (QtMultimedia), as INTERFACE 3.24 says. A GIF
  (`kind` video with `gif`: an MP4) plays through `VideoFeed` instead, silent and looping, in its
  bubble while the conversation moves (`moving`: attended, no viewer over it) and at least half
  of it is in sight held on its first frame otherwise; and in the viewer
  while shown. The neighbours either side in the viewer start no decoder. A real `.gif` file
  (`MessageMedia.animatedFile`, the one test the bubble and the viewer share) plays through
  `AnimatedImage` the same way. With Reduce motion on nothing plays in the bubble by itself: a click
  opens a GIF in the viewer, where it plays, and a sticker, which has no viewer, plays in place.
- `ViewerPicture` maps a message onto the shared `ZoomablePicture` (its still as the file, a `.gif`
  file as animated) and adds the looping clip. The strip is the shared `MediaStrip`, given each
  message's still (`MessageMedia.stillOf`).
- The face in the details opens `FaceViewer` over the same `viewerHost`. `inbox.chat_info` fetches
  the full-size picture for WhatsApp and Telegram; Slack's is the 72 px one its lists use. Until it
  is in, the list's small one stands in.
- The viewer's strip keeps the shown picture always in its middle, the strip one
  motion with the pages (it sits at `at + towardNext` while they move, so under the fingers it
  moves exactly with them), and the wheel or two fingers on it look along it until the next step.

## Mail threads

A chat whose `kind` is "mail" (`chatState.chat.kind`, a Gmail thread; `ChatView.mail`) is the
same view with its parts swapped, so the peek and the window get it alike:

- Rows are `MailCard`s (full width, no day lines) built from each row's `mail` object: `from`,
  `address`, `to`, `cc` (one line each, "" when none), `when`, `rich` (RichText), `attachments
  [{index, name, size, glyph}]`, `starred`, `original`. The folded line's first words are the
  row's plain `text`.
- Folding (`MailFolds`): the last row and every row after `#unread` start open, the rest folded.
  A card shown open stays open when a newer mail arrives, so nothing folds under the reader; a
  click on a card's head folds or opens it. Forgotten when the conversation changes.
- The composer becomes the reply box: Reply / Reply all, any number of files (`files`, each
  from `choose_file`, a drop or a paste), Ctrl+Enter sends (Enter is a new line), no voice, mentions,
  typing or link previews. `inbox.reply {message, text, everyone, files}`, `message` the mail a
  card's menu chose to answer, else "" (the daemon picks the newest mail not from you). A
  failure puts the words and files back, as a failed send does.
- A card's menu: Reply, Reply all, Star, Open original (`inbox.original`), Copy, Labels… (the
  thread's), Move to Trash (`inbox.delete`, two steps). An attachment chip calls
  `inbox.attachment {message, index}`, a spinner in its place while it is fetched.
  A card's head carries a paperclip (and the count past one) when its mail has attachments,
  folded or open; a thread's row in the list carries one when the daemon says `attached`.
- A mail's quoted history (`mail.quote`, rich text) hides behind a "•••" pill under the body;
  shown or not is kept per card in `MailFolds` until the conversation changes. The card's own
  `Grow` opens the room.
- The reply box is a Gmail draft (`ReplyDraft`): `inbox.save_draft` 2.5 s after the last change
  to its words, files or Reply/Reply all, at once when the conversation changes, and
  `inbox.drop_draft` once emptied. Saves to one draft go one at a time (`MailDraft`); a send waits
  for the one out, so it can't make the draft again after Reply dropped it. Files, Reply all and
  the answered mail are kept per chat for the view's life, beside the words in `drafts`. A mail
  chat opened with nothing written here but a `draft` on the chat is filled from `inbox.draft`
  without taking the keyboard. A row's "Draft:" is the words written here, else the chat's
  `draft`, except on the open chat.

## A new mail (NewMailPage)

`NewMailPage { service; draftChat; saver }` takes the window's pane. `closed()`: Escape or
Discard; `sent(chat)`: `inbox.compose` answered (the window opens `chat`, or the list when "").
To, Cc and Bcc are `AddressField`s (a `ChipField` asking `inbox.people` 160 ms after the last
key; a chip shows the name and has the address as its tip; one that isn't `x@y.z` is drawn wrong
and stops Send). Saved like the reply box, through the window's `MailDraft`, whose first answer
is the thread later saves and Send pass. A failed send says why under the fields and keeps all.
Discard asks first when anything is written or a draft exists.

## The camera (ComposeCamera)

- "Camera…" is the paperclip menu's second entry; mail and the replies pane attach files only,
  so they have no menu and no camera. It opens design `Viewfinder` over `viewerHost ??` the view,
  laid and blurred exactly as the viewer is, and follows `camera` only while visible: through its
  closing motion too, so the key (and the picture) stays until it is gone.
- The picture is mars-camera's preview of the selected camera (`camera.selected`, passed as
  `Viewfinder.cameraKey`; `VideoFeed { source: "camera:KEY" }`, which holds that camera on while
  it plays): the half with the look, the one `camera.snap` and `camera.record` capture.
  It is not mirrored here: the stream applies Settings > Camera's Mirror to both, so what shows is
  what is sent.
- Photo: `camera.snap {}` -> `{path}`. Video: `camera.record {on: true}`, then `{on: false, keep:
  true}` -> `{path}`; `recording` comes from the topic. The path goes to `Composer.attach`, as a
  chosen file does. Closing while recording sends `{on: false, keep: false}`; core also drops a
  clip once nothing but the clip reads the camera, so a UI that dies can't leave one running.
- A failure's words (`msg`) stay in the stage's middle until the next press; an answer that
  comes after the viewfinder closed is dropped. While recording, a click beside the picture
  doesn't close it (`MediaStage.keptOpen`): a stray click would lose the clip.

## Selecting messages, and a sender's card

- `ChatView.selecting` + `selected` (an id→true map) hold a selection mode, entered from the
  bubble menu's "Select" (`ChatView.selectable` gates it: a real message in a normal chat, not
  mail, replies, listed-elsewhere, or the narrow peek). While it is on the composer is replaced by
  `SelectBar` and each row shows a `RoundCheck`; a tap anywhere on a row toggles it (the row's
  `MouseArea` over the body), Escape/Cancel leaves (`stepBack`). The bar's acts reuse the per-
  message verbs across `selectedRows()`: Forward (one `ForwardPicker` ask, then `forward` each),
  Copy (`[date, time] Sender: text` lines, "You" for your own), Star/Unstar (all),
  Delete (for-everyone only when every row is yours and in time, as the single-message menu).
- A group bubble's name (`MessageLead`) and face (`MessageRow`) open `MessageMenu.openSender`: a
  `SenderCard` header (face, name, org) over one act, Message <name> (`openChat(message.sender)`,
  the raw account `sender` id, as `DetailsMember` opens a member). `sendable` gates it to a real
  message from someone else in a group.
- Reply privately (the message menu and the sender card, where the chat state has
  `private_replies`: WhatsApp) opens the sender's own chat with the group's message in the reply
  strip, `replying` carrying `group` and `groupName`. The sender's id may stand for a chat kept
  under another one (`moved_to`), and changing chats clears the composer, so `followMove` puts the
  reply back.

## Clipboard, links, failed sends, reads

Every acting command answers `denied` in a dev core; the view shows the refusal where it shows
its failures (the field's placeholder, `ChatView.complain`).

- Ctrl+V in the composer or a new mail's body attaches before it pastes words (`PastedFiles`):
  copied files (`x-special/gnome-copied-files`, or a `text/uri-list` naming a `file:` URI) go
  through `fileops.clipped`, as the explorer's paste does; else a copied picture is saved by
  `Shell.pastedPicture`. A chat takes the first file, mail all of them. Plain-text paths and web
  links stay words. The narrow peek has no paperclip (`attachable`), but a paste and a drop
  attach there too. A drop lands anywhere on the conversation (`DropCover` in ChatView) and takes
  as many files as a paste does. Dropped on a chat's row it opens that chat and attaches there,
  never sends; held over a row for `dropOpensMs` it opens the chat. `Composer.landing` keeps the
  files until the chat's state is here: before that nobody knows whether it is mail.
- A downloaded photo, video or document drags out as a copy (`MessageLift` on the bubble,
  `MessageCarry` in ChatView, `inbox.named_file`); one not downloaded doesn't drag. The drag
  belongs to ChatView because holding it over another chat's row switches chats, which destroys
  the bubble it started on while the drag still runs. The chat it came from offers no drop.
- `clipboard.copy {text}` (Copy, a one-time code, an invite link). Media goes through
  `ChatView.copyMedia`: `fileops.clip` + `Shell.offerFiles(types, path)`, as the explorer's
  Copy does (fetching first with `inbox.fetch {for: "copy"}` when the file isn't here yet).
  Copy and Save As end with "Copied" / "Saved" in that bubble's stamp for `doneNoteMs`
  (`ChatView.showDone`): the bubble is where the download was showing, and the composer's line
  is out of sight. It offers several types at once, which `wl-copy` can't: a picture as decoded
  image data (png and friends) plus its own bytes; any file as `text/uri-list` and
  `x-special/gnome-copied-files`, so a chat box pastes the picture and a file manager the file.
  Offered from the viewer (button, Ctrl+C) and the bubble menu (Copy image / video / GIF / sticker).
- A download under way (the row's `fetching`) stops from the bubble menu's "Stop download" or a tap on
  a picture's percent mark (it turns into a cross under the pointer), through `ChatView.stopFetch`
  (`inbox.cancel_fetch`). The stopped fetch answers code `canceled`, which `act` never puts in the
  composer's line.
- A right-click or long press on a link (in a message's words, a mail's body or its trimmed
  content, a link card) leads the menu with Copy link: the href, not the words shown. A `mailto:`
  link gives Copy address (no scheme, no `?subject=`); a mention gives nothing.
- A failed send stays in the thread as a row with `ticks: failed`; the error's `detail.message`
  names it. The composer sends `inbox.drop_unsent {message}` for it when it puts the words back
  into an empty field (with the message they answered), and leaves the row when the field has new
  text or another answer was begun. If another chat is open by then, the words become the draft of
  the chat they were for: core drops a closed chat's unsent rows.
- `inbox.typing {what}` is sent on every key; core tells the daemon at most every 8 s and takes
  it back 5 s after the last one. The view sends "" when the field empties.
- Reads: `inbox.search`, `message_info`, `starred`, `chat_info`, `place_search`, with the shapes
  in INTERFACE 3.24 "As built (conversation)". Members (for "@") and a link's preview are read
  through `inbox.call_method` (Members, LinkPreview).

## Replies (a message's replies, Slack's threads)

- The replies pane (`RepliesPane`) is a second `ChatView` with `parentId` set, in the details'
  place (one of the two at a time) and covering the conversation when narrow. It shows
  `inbox.replies/SVC/CHAT/PARENT` and `inbox.replies_head/...` (loading, more, typing, its
  `pageState`); `chat` still comes from `inbox.chat/SVC/CHAT`. `act` and the direct `send`,
  `send_file`, `more`, `attend` and `typing` calls carry `parent` (`placeArgs`; core's `arg_key`
  reads it for every verb), sends `in_chat` too ("Also send to", not offered while a file is
  attached: no app sends a file to both).
  Recording a reply is refused by core for now, so the pane has no mic.
- QML refuses a `ChatView` made inside a file `ChatView` makes ("Cyclic dependency" at load), so
  the pane loads `ChatView.qml` by URL, and the inner view reaches the outer one through `host`
  (picks, closing) instead of signal handlers, whose parameter types qmllint can't resolve across
  the cycle.
- The inner view is kept once made: closing empties its `chatId` (its topics go) so a reply's
  words stay in its `drafts` under `SVC/CHAT/PARENT` for as long as the conversation view lives.
  Its sizes are the narrow ones (`compact`) in the window too: the pane is `repliesWidth` wide.
- Whether a chat has replies is the chat state's `replies` (the app's flag): the reply button and
  the menu's "Reply" become "Reply in thread", which opens the pane (inside the pane it only takes
  the keyboard). A message with `replies` shows the strip under its bubble, a reply also sent to the
  chat its `in_chat_rich` (else `in_chat_line`) over it; neither shows inside the pane.
- Chats of kind "threads", "activity", "scheduled" (listed elsewhere) have no composer. Their rows
  carry core's `opens {chat, parent, message}`: with a `parent` the pane opens on that chat's
  replies beside the list, else `messagePicked`. The head over each row is `origin_name` and
  `activity_line` (or a scheduled row's `goes`).

## Availability (Slack)

- The head's line: typing (the chat state's `about`) first, then its `status_line`, then
  `about` and `subtitle`. The mark rides on the head's face, the status emoji after the name.
- A sender's status emoji follows their name in a bubble's lead (`sender_emoji(_file)`).
- Member rows in the details have faces, so a
  channel's members can carry their marks. The marks come from `inbox.chat_marks/SVC/CHAT`,
  followed only while the details show (its people are watched only then); `chat_info` is an
  answer, its members' marks only as they were then.

## Slack's channels and the rest

- "Send later…" is the send button's right-click or hold menu where the chat state says
  `schedules`: Tomorrow and Monday at `scheduleMorningHour`, or a day and time (`WhenPicker`).
  Not while replying, editing, holding a file or with "Also send" on: `inbox.schedule` carries none of those.
  The same `ScheduleMenu` is a scheduled row's Edit time; Send now is `reschedule` at 0.
- A channel's details (kinds channel, private): its topic (chat_info's `about`) edited in place,
  Add people (a search on `inbox.people` opening under the row), "Leave the channel…".
- A clip's transcript folds under its voice note; folds of a message's parts (a mail's quote, a
  transcript) live in `MailFolds.partShown` until the conversation changes.
- A reaction pill's tip names who reacted, asked (`Reactors`) each time it is hovered.
- "#" suggests the account's channels (its chats list, kinds channel and private) in chats whose
  state has `replies`; "@" shows Slack's @here/@channel ("!…") and groups ("S…") as such.
- ":" and two letters or more offers emoji (`EmojiOffer`, core's `emoji.suggest`: the picker's
  ranking and your most used), in every composer; ":)" and "10:30" ask nothing. A pick counts as a use.
