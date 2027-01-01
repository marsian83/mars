# bus: the `org.mars.Inbox1` contract

Every service has the same shape on the session bus so the shell never learns a protocol:
`org.mars.Inbox.<Service>` at `/org/mars/Inbox`, interface `org.mars.Inbox1`. Method names,
argument order and types, and signal names are the contract with the shell: never change
them. The surface is listed in README.md; this file holds what the types don't say.

## Properties

- `State`: "starting", "pairing", "password", "sign-in", "connecting", "connected",
  "logged-out". `Password` is: scanned, and the account asks for its two-step verification
  password. `SignIn` is: no account yet, or its password stopped working, so an address and
  password are asked for.
- `PairingCode`: the QR to draw while pairing; the password's hint while "password"
  (`Password(text)` answers); the address last used while "sign-in" (a mail account answers
  `SignIn(address, password)`).
- `Account` is who is signed in, once known. `Unread` counts chats with something unread,
  neither muted nor archived. `Title` and `Picture` are what the account shows itself as (a
  workspace's name and icon, "" for the app's own). `Me` is your own name, picture and
  availability, `{}` for a service without one.
- `Call` is the call there is right now, all empty for none.

## Methods

- `Stream(chat, message) -> (file, whole, checked)` is a video's file as it grows.
  `CancelMedia` stops a Media or Stream fetch under way; whoever waits for it is answered
  "stopped" and no half file stays.
- `Typing(chat, what)` is "typing", "recording" or "". `StopRecording(send)` answers the new
  id, empty when dropped.
- `MuteChat(chat, until)` is seconds, 0 unmuted, -1 for ever.
- `Members(chat)` is a group's members, to mention ("@" and the first part of the id).
- `Press` presses one of a message's `buttons` and answers what the bot said.
- `Reply(chat, message, text, everyone, files)` is a mail's answer, to its sender or to all.
  `Original` is a mail as sent.
- `FindChats` is the service's own search where it has one (Gmail's), else ListChats'.
- `Draft(chat)` answers `{message, everyone, to, cc, bcc, subject, text, files}`, `{}` for
  none. `Compose` answers the thread, "" when not filed yet.
- `ListReplies` is oldest first, the message itself first once the page reaches the first
  reply. `Reactors` is `[(emoji, [names])]`.
- `Workspaces()` lists `(id, name, domain, icon file)` while "sign-in".
- `Availability(people)` answers what is known of each now; `Watch(people)` says whose is on
  screen (`[]` once nothing is).
- `ScheduleSend` makes a row of `~scheduled`; `Reschedule(id, at)` with `at <= now` sends now.
- `StatusChoices` is `(emoji, text, when it clears in words, seconds)`. `HuddleLink` answers
  an address to open it at.

## Signals

- `Progress(chat, message, done, total)` is bytes of a message's media fetched so far, (0, 0)
  when the fetch stopped or failed; the message comes again once it is whole.
  `Checked(chat, message, upto)` is bytes from the start checked, so playable (Stream).
- `Message(chat, message)` is new, or the same id again when it changed (an edit, its media).
  A reply comes as Message with `parent` set, and its parent again with the new summary.
- `History(chat)` says older messages arrived (empty: of many chats).
- `Missed(chat)` says messages are missing between those shown and the newest (Telegram skipped
  them): the chat is listed again from its newest, and the rest comes as older messages.
- `Open(chat)` says a notification was clicked; `OpenReplies(chat, parent)` follows it when
  the click was on a reply.
- `Activity(chat, activity)`: `what` is "typing", "recording" or "" (Slack: only in the chat on
  screen, or among its replies on screen), `parent` the message whose replies it is among, else
  "", `person` the id their messages have as `sender`, `name` and `picture` (a file) empty until
  known. `Presence(chat, online, last_seen)` is for the
  person of the chat on screen. `Availability(person, availability)` is for someone watched,
  or a one-to-one chat's person.
- `CallReaction(who, emoji)` is a reaction in a group call, shown a moment over it.

## Dictionaries

- `Call`: `state` is "ringing" (theirs, yours to answer), "calling" (yours, not answered
  yet), "connecting", "active"; `since` is when it started ringing, then when it connected
  (seconds). `video_in` and `video_out` are the files the shell reads the call's H.264 from
  (theirs, and yours to show you yourself; empty without video). `turned` is quarter turns to
  show their picture (their phone's way up). `camera_note` is "" nothing, "off" (the camera
  key) or "silent" (on, no picture has come). `sharing` is a screen or window shared in the
  camera's place. `silent` is a call from a muted chat: the shell shows it and doesn't ring (the ring
  is the shell's alone, never ours). For a group call `people` is `(id, name, state, hand raised, picture file
  or "")` of everyone but you, `hand` is your own, and `pictures` is `(id, pipe, quarter
  turns)` of those with a camera on, each its own pipe (`video_in` is a two-person call's).
- `Availability`: presence ("active", "away", "" unknown), paused, huddling and a custom
  status: emoji (a character, or ":name:" for the workspace's own, its picture in
  `status_emoji_file`), words and when it clears (seconds, 0 never). One-to-one chats carry
  their person's, flat, under the same names. `Me` adds `away_by_hand` (away because you said
  so, not for being idle: stays until you say otherwise) and `paused_until` (seconds, 0 not
  paused).
- `Draft`: a mail not sent yet (a thread's answer being written, or a new mail). Its `message`
  is the mail it answers ("" for a new mail, or the thread's newest from someone else);
  `everyone` answers all the answered mail went to. One with nothing written in it is dropped
  on save.

## Behaviour that must stay

- `Landing`: a message's file on its way is shared by everyone who asks for it meanwhile (a
  second ask, opened while it was fetched as it came, or copied or saved while it is opened,
  waits for the one download instead of starting its own into the same file). The first ask
  decides whether it counts as "asked" (opened by you); stopping it ends it for all.
- `Bus::start` takes the name with replacement allowed: one daemon per service, a new one
  takes the name and the one that had it exits (a unit starting while a hand-started one
  runs, a restart that overlaps). It listens for losing the name before it asks for it, or
  a name taken at once would leave two daemons on one account.
- `Inbox::list_replies` asks the store for one more than `limit`: that says whether older
  replies are held; if not, the page reaches the first reply and the parent goes first.
- `Inbox::react` sends an empty emoji when the store already holds that emoji (ignoring the
  emoji-style mark U+FE0F) as yours, which takes it back.
- `inbox.rs` is one `#[zbus::interface]` impl: zbus allows one block per interface, so the
  file stays about 850 lines.
- The D-Bus methods in `inbox.rs` keep every argument (they are the wire signature); the
  `Backend` methods behind them take the structs in `outgoing.rs` instead. `SendReplyFile`'s
  `in_chat` reaches no service: none sends a file into the chat as well as the thread, so the
  shell doesn't offer it with a file.

## Backend contract

Default bodies in `backend.rs` fail with "this service has no/can't ..." for what a service
lacks; a few answer empty.

- `send_text` has a link preview unless told not to.
- `media` fetches a message's file and answers where it is; `media_asked` is the same when
  you opened it (where a photo or sticker is gone from the server, the phone is asked once to
  send it again). `cancel_media` is only for fetches that go on apart from whoever asked (a
  streamed video); a Media fetch stops when dropped. `stream` says at once where a file
  grows, whether it is whole and whether it is checked as it comes.
- `more_history` brings older messages later, announced by History. `listed` lets a service
  bring in a chat the store holds only part of. `dress` fills in what only the service knows
  of a message (a photo's size and preview).
- `address` makes a chat of a search that isn't one yet (a phone number typed in). `search`
  fetches matches the service holds but the store may not (chat "" for every chat).
  `find_chats` is None for a service without its own search.
- `react` receives an empty emoji to take your reaction back. `delete` is for everyone (ours)
  or only our devices.
- `list_messages` lets a service list a chat it keeps elsewhere (Slack's `~threads`); None
  means the store's. `listing_replies` brings in replies the store lacks before they are
  read. `reply` with an empty message answers the thread's newest from someone else.
- `viewing` and `viewing_replies` name what is on screen now (empty for none) and need no
  notification. `me` is None for a service without availability.
- WhatsApp Status posts are messages of the chat `status@broadcast`, a day long.
