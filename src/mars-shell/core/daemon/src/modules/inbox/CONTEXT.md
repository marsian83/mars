# inbox: the bridge to the inbox daemons

Facts the code can't show. The daemons are src/mars-inbox (`org.mars.Inbox.<Service>` on the
session bus, object `/org/mars/Inbox`, interface `org.mars.Inbox1`, separate processes). The
UI reaches the daemons only through core.

## The gate (bridge.rs)

- `bridge::READ` is the dev host's READ_ONLY list less Media, Stream and ViewingTopic: those read
  the account but write files into the daemon's cache, or change which forum topic it fetches.
  Gmail's Attachment, Original and Draft (it fetches the draft's attachments) also write into its
  cache, so they stay out of READ too, and `inbox.draft` answers `denied` in a dev core. FindChats
  and People are reads: FindChats brings threads into the daemon's store as ListFolder does, and
  nothing changes on the account.
- Everything else only in a core that may act (`--allow inbox`, or not observing), never a dev
  core: a dev core never downloads into your data, sends, marks read, asks the phone for more
  history (MoreHistory) or tells the daemon a chat is on screen (Viewing).
- Every method of mars-inbox's bus.rs the shell calls is typed in `bridge::call_json` (reads)
  and `acting_call_json` / `told_call_json` (the rest). Any other method answers `failed`
  ("isn't a method core calls"), and an `inbox.*` command core doesn't know `unavailable`.
- The formatted reads (`inbox.search`, `message_info`, `starred`, `chat_info`, `place_search`)
  and `inbox.folders/*` call only gate reads, so a dev core answers them.
- Every call goes with NoAutoStart: asking never starts a daemon.
- Each method is typed in `bridge::call_json` from mars-inbox's bus.rs, so the passthrough
  (`inbox.call_method`) can only make calls of those shapes. A failed call answers with the
  remote error's message without its name, as the client does.
- The Demo stand-in (`org.mars.Inbox.Demo`, `daemon/tests/standins/fake_inbox.py`) is left out in
  the live profile only. The Slack stand-in (`fake_slack.py`, same folder) takes a real account's name
  (`org.mars.Inbox.Slack`), so it refuses the user's session bus and runs only under
  `dbus-run-session` or a test's private bus.
- Browse is a read too (it lists channels you could join; nothing changes). Join,
  CreateChannel, DescribeGroup, ScheduleSend, Reschedule and HuddleLink act: HuddleLink only
  serves `inbox.huddle`, which opens the browser.
- ListReplies, Workspaces, Reactors, Availability, StatusChoices and EmojiFile are reads; the
  rest of Slack's (SendReply, SendReplyFile, MarkRepliesRead, Follow, ViewingReplies,
  ChooseWorkspace, Watch, SetPresence, PauseNotifications, SetStatus) act. Watch acts: it makes
  the daemon ask Slack about people, which a dev core must not cause.

## Acting (acting.rs)

- The thread's own calls go out like this: MarkRead as the newest is seen
  while attended, MoreHistory when the daemon has no more, Viewing(chat) as an attended chat
  opens and every 20 s while it stays attended, Viewing("") when attention goes or the last topic
  of an open chat closes (unless another open chat of that service is still viewed).
- `inbox.send` into an open chat whose first page is here puts your message in at once as
  `sending-N` (status 0, `as_sent`); SendText's answer names it, and the
  daemon's Message with that id (or, before the answer, the oldest expected with the same words,
  `@~ ` read as `@`) takes its place under the daemon's id. Not sent: it stays, marked failed
  (status 9), and the `failed` reply carries `detail.message` (its id). Core can't see the reply field, so the ui drops it
  (`inbox.drop_unsent`) when it puts the words back into an empty field. `inbox.send_again` sends its words again.
- `inbox.send_file` shows at once the same way (through `sending()`/`expect`, not `Acted::Done`):
  a `sending-N` whose `kind` is the path's extension (image/video/audio, else document) with the
  local `path` as `media`, its own preview while it uploads. SendFile's answer names it and the
  daemon's Message replaces it by id; failure, `send_again` and drop work as for text. A video's
  `poster` is its first frame (`video_stills`: ffmpeg on one thread, one video at a time, at
  most 640 px wide, kept a week in `~/.cache/mars/inbox-video-stills`). About 0.1 s and 90 MB
  for a 1080p clip, 150 MB for 4K HEVC, only when a video is sent.
- The message that replaces a `sending-N` keeps `list_id: sending-N`, so the ui updates that row
  in place: a new row would play the arrival a second time. The bubble also keeps the files the
  shell sent with it (`media`, the video's `poster`) over whatever the service's updates name
  while the thread is open: a picture whose file changes shows its blurred thumb until the new
  one loads, even when both are the same frame (WhatsApp makes its own poster of a sent video).
  Only the shell's own sends: Telegram clears `media` when a photo is replaced, and that must
  fetch the new one.
- `inbox.reply` (Gmail's Reply) shows at once the same way, as a `sending-N` of kind "mail" that
  keeps `everyone` and `files`, so `send_again` repeats the same reply. The daemon's copy of a
  reply carries the quoted original below the words, so it is matched by id alone: a Message
  that comes before the answer stays, and the placeholder goes once the answer names it.
- Mentions come as `[{name, id}]`; the words go out with each name as `@` and the id's digits,
  longest name first. "all" stays as typed.
- `inbox.typing`: the daemon is told "typing" at most every 8 s and
  "" 5 s after the last one, or when the ui says "" (only if it was told).
  Sending ends it without telling. The ui should tell it on every key: core
  can't see keys.
- `inbox.fetch {message, open, for}` (MediaAsked) shows "Fetching…" in the stamp ("Copying…"
  with `for: "copy"`, "Saving…" once a Save As place is picked; asked again, the count stays and
  the stamp keeps the bigger reason) and `progress` (a share, 0 then the daemon's Progress in
  whole percents) until it answers; a picture or a voice note then shows the file; with `open`
  anything else is opened through `spawn.open` (so it needs `--allow spawn` too).
- `inbox.fetch`, `inbox.media`, `inbox.save_as` and the pickers have no command timeout: they
  answer when a download of any size lands or when the person closes the picker.
- `inbox.save_as {message}` (a message on screen) starts the same MediaAsked as `inbox.fetch` and
  opens the picker in save mode (key `inbox.save`) at once, so you pick while it downloads; the
  file is copied from the daemon's cache once both are done, through `.NAME.mars-part` beside it.
  Answers `{path}` ("" when the picker was closed; the download goes on into the cache). The
  name offered is the file's own (`title`), else "Video 2026-11-28 at 14.03.22.mp4".
- `inbox.named_file {message}` (a message on screen whose file is here) answers `{path}`: the
  daemon's file under the name Save As would offer, for dragging it out (the daemons name files by
  message id). It is a hard link in `~/.cache/mars/inbox/named/`, not a symlink: a file manager
  copies a symlink as one. Only ever offer it as a copy; an edit in place would change the chat's
  file too. `mars-cleanup` (`inbox-named`) removes old ones.
- `inbox.cancel_fetch {message}` is CancelMedia: the daemon stops that file's download for
  everyone waiting on it and answers each ask "stopped", which core turns into code
  `canceled`, so the UI says nothing, and a Save As waiting on it ends the same way. An asked
  row has `fetching: true` while its download runs.
- A message's file is downloaded once however many ask while it comes: the daemon's bus joins a
  second Media or MediaAsked to the one under way (`mars-inbox` `Inbox::landed`), so a fetch, a
  copy and a save of one file share one download.
- `inbox.attachment` and `inbox.original` open the file the daemon answers through `spawn.open`
  (an attachment is fetched on first ask; the original is an .html file for the browser).
- `inbox.choose_file` / `inbox.pick_file {purpose}` open the shell's file picker (`files.pick`
  through `util/file_chooser.rs`, keys `inbox.attach` and `inbox.status`); acting, since it puts a
  window on the screen.
- `inbox.account_add {unit}` is `systemctl --user reset-failed`, then `enable --now`
  `mars-inbox@UNIT.service`; `account_remove {name}` asks the daemon to Logout (at most 8 s,
  only when connected), then `disable --now`.
- Gmail has no phone to link: its daemon waits in State "sign-in" (the address last used in
  PairingCode, the row's `hint`) for `inbox.account_sign_in` (SignIn, an app password). cmdlog's
  SECRETS hide that password and `account_password`'s, and `call_method`'s arguments for any
  method named for a password or a sign-in.
- Several accounts of one app: the first is the unit `mars-inbox@whatsapp` and the service
  `WhatsApp`, the next `whatsapp2` and `WhatsApp2` (the daemon names its bus after its unit).
  `look::app_of` reads the number off, so a second account looks and acts as its app; a unit
  is always its service's name in lower case. Each app stays addable, as its next free unit.
- `inbox.accounts` (account_rows.rs): rebuilt on every service change and verb.
  "Starting…" for an added unit lasts until its daemon shows up or 30 s; a failure stands on the row
  (key: unit, or the account's name) until the next try. The scan code's modules come from
  `qrencode` once per code. `installed` is `$MARS_PREFIX/bin/mars-inbox` existing.
- `inbox.view_status` only for a post of someone else's not yet seen; `inbox.mute_status` changes the strip once the daemon said yes.

## A message as the bubble shows it (bubble.rs, markup.rs)

- Each row of a conversation carries the bubble fields (INTERFACE 3.24), kept with
  the bubble and worked out again when its message or status changes.
- `rich` is Qt StyledText, written from look.markup's rules. StyledText isn't Pango: `<span>`
  doesn't exist (a quote's bar is `<font color="#73808080">`, a name `<a href="mention:N"><b>`,
  code `<code>`, which StyledText draws in the body font: it can't draw an inline monospace,
  `<font face>` is ignored and `<pre>` breaks the line), and it folds every run of whitespace,
  a line break included. So a line break is `<br>` and every space that isn't a single ASCII
  space after a word is a character reference, which StyledText keeps as it is.
- Crossed marks turn plain: a nesting check of the tags made.
- A bare address is linked as `https://` after the marks are drawn (web_addresses.rs), so a mark
  around it stays and code or a mention keeps its words. As WhatsApp Web does, any name whose
  last label is a real ending links, in any case (`README.md`, `B.COM`, `done.Now` too): the
  endings are the last labels of the Public Suffix List (`publicsuffix-list`, read once, the
  first time a message needs it; without the file nothing bare links and the log says so).
  A name is read in ASCII, so the list's non-Latin endings are left out. Unlike WhatsApp Web, a
  name joined to a word or sign (`@`, `#`, `-`, `_`, `/`, an accent) or followed by one stays
  words, a call (`df.info()`) too, and both kinds of link end before look.rs
  `LINK_ENDS_BEFORE`. A path is scanned once for every address that starts inside it, so a
  crafted message costs one pass. Marks inside a bare path cut it at the mark
  (`x.com/*new*`). Telegram's `Url` entities aren't carried, so one rule serves every service.
- `\d` (one-time codes) is Unicode's Nd, the regex crate's `\d`; `\w` is look.rs `word`.
- A document whose name has no extension says its type as Gio does: `MimeDb::description` (an
  alias as the type it stands for), else "TYPE type".

## Mail (mail.rs)

- A chat of kind "mail" is a Gmail thread; each of its rows carries a `mail` object beside the
  bubble's fields. Its `rich` is the daemon's `html` as it comes (the daemon already cut it down
  to the tags Qt's RichText draws), else the plain text escaped, links and bare addresses made links and line
  breaks `<br>`, without the chat marks: a `*` in a mail is a star.
- `to` and `cc` name people as the head of a mail does: the name of each "Name <address>", the
  address where there is no name, and "me" for the service's `Account` (the signed-in address,
  in any case), read as the chat opens.
- `when` is the moment as a photo's (day, month, year, time), not a "Yesterday": shown fields are
  kept with the bubble and not worked out again at midnight, only in a new time zone, which moves
  the day lines too (`Thread::follow_zone`).
- An attachment's `glyph` is the code point the ui's document card draws for the same
  `doc_kind` (bubble.rs `kind_of`); `index` is its place in the daemon's list, which `Attachment`
  takes.
- `quote` is the quoted history the daemon cut off the body (`quote_html`, else `quote`), made
  the way `rich` is.
- An app that writes mail (`look::App::is_mail`: Gmail) is the only one core asks for labels,
  drafts, a new mail or people (mail_acts.rs): those verbs answer `unavailable` "WhatsApp can't"
  for any other app before anything is called, since the other daemons answer them with an error.
- Its folder pills start with "Inbox" (key 0, the plain list) where Telegram's start with "All";
  ids from 1000 up are the account's labels (`label: true`). Folders is asked again on every
  `History("")` of that service while `inbox.folders/SERVICE` is followed: the daemon announces a
  changed label list that way.
- A mail folder's list and a find (`/find/Q`, FindChats: the account's own search) are what the
  daemon answered, archived threads included. A ChatChanged updates a chat listed there in place
  and nothing else comes in; they aren't asked again 0.4 s later as Telegram's folders are, since
  each asking is an IMAP search. `History("")` asks them again like every list.
- An open conversation's chat is what GetChat said, except `name`, `picture`, `labels`, `draft`
  and `huddle`, which follow ChatChanged (a contact saved or renamed while the chat is open, the
  chat state's `labels`, the reply box's draft and the head's "Huddle on" must be current). A
  ChatChanged reaches every open conversation of that chat, reply threads included; only the
  chat itself asks its pins again. A blank `name` never replaces a name.
- `inbox.save_draft` and `drop_draft` are quiet: the ui shows neither a wait nor a failure (it
  saves again on the next change); core logs a failure at info and still answers it.

## Maps (places.rs)

A place sent without a picture gets OSM tiles at zoom 16, drawn at 128 px, around it for a
300x150 card (`map_tiles`: those on disk). Kept in `~/.cache/mars/maps` (the user's cache, also
from a dev core: `options::user_dir`). A core that may act downloads with curl, two at a time;
a 403 or 429 stops asking for 10 min, a tile that didn't come is asked again
after a minute. A dev core only looks on disk. Every place of a loaded page asks. `MARS_CORE_MAP_TILES` points tests at a fake server, as
`MARS_CORE_NOMINATIM` does for `inbox.place_search`.

## Topics and commands (the protocol)

- `inbox.services` (list), `inbox.bar`, `inbox.call` (state): the services and the bar's feed. A state topic drops null keys, so "no call" is `{"on": false}`.
  Of several services' calls the one shown is the first ringing one that is a service's own
  (no `phone`), then a phone's that can be answered here (`answer` or `taking`), then any ringing
  one, then the first: a WhatsApp call that also rings on the linked phone shows as WhatsApp's
  own, answered without Bluetooth; when the phone's WhatsApp is another account, only the
  phone's call rings and it shows.
- While the call in `inbox.call` rings, the laptop rings: `sounds.ring` starts when a call starts
  ringing and stops when none does, when Answer or Decline was pressed (`taking`, `ending`) and when notify's rules say
  so. The sounds module owns the repeating; the Inbox only says start and stop.
- Whether a call shows and rings is one answer (`call_manner.rs`), read from `notify`'s `calls` under
  the app's key (`inbox/whatsapp`, `inbox/phone` for every linked phone), so the ring can't sound
  without its card. In a quiet time neither comes, unless the app has Show During Do Not Disturb: the
  ringing call goes out with `quiet: true` and the ui opens nothing, and it stays so if it is answered
  elsewhere; answered here (`taking`) it shows. Of several calls the ones let through come first. While
  others see the screen a call says only what `SAID_TO_ANYONE` lists, from its ring to its end: no name,
  number or picture. One that begins in the middle takes them away, and they come back after it. The
  call that shares the screen itself keeps its faces while nothing else shares, records or mirrors it:
  its people are the ones who see it.
  Until notify has published its rules a call rings and says as little.
- The ring is core's alone, one loop for however many calls ring; the services' daemons make no sound.
  `silent` in the Call dict (a muted chat) keeps the card and drops the ring.
- A phone's call is counted once as it rings (`notify.count`, "Phone Calls"), since it posts no note
  to be counted by.
- `inbox.overview` {empty, views, status_services}: the peek's empty text, the switcher's views
  with their unread counts. The peek's line under its title ("3 unread · WhatsApp · Telegram") was
  removed 2026-11-19; the goldens still record it.
- `inbox.recent`: each connected service's latest 40 chats, for the launcher. Asked
  as a service connects, and 3 s after ChatChanged or History.
- `inbox.chats/peek[/LIMIT]` and `inbox.chats/VIEW[/LIMIT[/archived|/search/Q|/folder/N|/find/Q]]`
  (VIEW: you, all, or a service; `find` only for a service), while followed. The peek asks every
  connected account for its newest LIMIT and keeps the newest LIMIT of them all, so its order is
  exact at any length; it ends in `more`
  when an account gave LIMIT rows or more were gathered than kept. A search or find that
  strips to nothing and folder 0 are the plain list.
- `inbox.thread/SERVICE/CHAT` (list) and `inbox.chat/SERVICE/CHAT` (state), while followed;
  either opens the conversation. `inbox.thread/SERVICE/CHAT/N` is a forum topic's messages alone
  (day lines only over days with some), telling the daemon ViewingTopic(chat, N), and 0 once no
  topic of that chat is followed.
- Accounts hidden from All (`inbox.show_in_all`, hidden_in_all.rs) leave `inbox.chats/all/...`
  only; For you and their own view keep them. The set is kept in
  `~/.local/state/mars/inbox.json` (`hidden_in_all`); a dev core changes it in memory only.
  saved.rs writes the whole file (with the DND ask's keys below) each time any part changes.
- `inbox.folders/SERVICE`: Telegram's folders ("All" first, key 0; empty without folders),
  asked as it opens; Gmail's labels the same way (Mail above).
- `inbox.status`: the Status strip, loaded while the window ("messages") shows, its times said
  again every 60 s.
- Events `inbox`: `inbox.signal {service, name, args}` for every signal. Open (a notification
  was clicked) also goes to the UI as `ui.open {panel: "inbox", args: [service, chat]}`, as the
  bar does; OpenReplies comes right after it for a reply's, as `args: [service, chat,
  "replies", parent]`.
- Commands: `inbox.more {service, chat}`, `inbox.newer`, `inbox.latest`, `inbox.go_to {.., message}`, `inbox.reload {topic}`, `inbox.attend {service, chat,
  attended, bottom}`, `inbox.call_method {service, method, args}`, the formatted reads, and the
  acting ones (INTERFACE 3.24 lists them), each answering `{result}` unless it names its answer
  (`{answer}`, `{link}`, `{path}`, `{rows}`, `{sections}`, `{places}`).

## Daemons and their properties

- Which run: ListNames once, then NameOwnerChanged (arg0namespace `org.mars.Inbox`). What each
  says: GetAll, then PropertiesChanged. GetAll's answer replaces what came before it. A
  generation number drops a GetAll answer for an earlier owner of the name.
- `inbox.recent` lists services by name.
- `Unread`: a float is cut toward zero.

## Chat lists (chats.rs, chat_lists.rs)

- `ChatList` keeps two orders: as shown, and as made
  (`made_order`: the shown order, then new ones at the end). The made order decides ties and
  which row a full peek lets go (the first of the oldest).
- `update()` answers false when the list must be asked again: a chat pinned or unpinned, or a
  sectioned list (For you).
- While a list waits for answers, ChatChanged also updates the rows already gathered, so the
  slowest service's answer can't put back what the others' older answers said.
- A list that couldn't be had counts as empty: the other services still show.
- A search lists what the daemons answered, archived chats included, so it follows ChatChanged as
  a find does (Mail above): the chats found stay current and no other chat joins. A found chat
  pinned or unpinned asks the search again.
- For you reloads 0.4 s after a change it takes; a folder does too,
  since its rules may take a chat in or out.
- `Service::shown_name`: an unknown app never has twins. Twins show as "WhatsApp · <account>" in the
  switcher, the bar's tooltip and `inbox.call`'s `service_name`. Services.get finds a view's
  service by name in any case.

## Text and time (look.rs)

The `regex` crate lacks look-arounds, so `unmark` matches the marks by hand: an opening mark
not after a word character or mark and before a non-space, the first mark or line break after
it ends its inside, and a closing mark follows a non-space and is not before a word character
or mark. Word characters are `unicode::alnum` and `_`; space is `py::space`, which also takes
U+001C..U+001F. Links keep their marks.

## One conversation (thread/, conversations.rs)

- The first page is the newest 40 (ListMessages). Older pages go in above, only ids not here
  yet; the day line the old top carried goes when the page ends on its day. An older page with
  nothing new means the start of what the daemon holds; one that failed (Telegram asks the network
  after a jump) can be asked for again.
- A day line where a day starts, measured against the message placed before it as it was then.
  A "run" when the same sender wrote within 300 s. A plain photo or video with nothing of its
  own beside it joins the album the one before began, drawn in that one's grid.
- A message that comes again (an edit, its photo fetched) is the same row, changed, its album
  undone and drawn again. A poll whose only change is its counts stays the same poll. One
  deleted goes; its day line stays.
- `made` tells bubbles of one id apart, so a fetched photo only lands in the bubble it was
  asked for.
- The unread line ("3 unread messages") sits over the first unread message of theirs as the
  chat opens. `attended` and `stuck` start true as a chat opens.
- Photos, stickers and GIFs not here are fetched by themselves, two at a time, the newest first.
  Ones that couldn't come are never asked again, also across a reopening.
- MoreHistory is queued when the daemon has no more (the phone may); the History signal lets
  more be asked again, and an empty list opens again. The Missed signal opens an open chat again
  at its newest: a message that arrives always goes at the end, so a hole can't be filled in place.
- Going to a message that isn't loaded (`away.rs`) lists what is around it instead of paging there:
  the messages between would be thousands. The old list stays until the answer is in, so one that
  is gone changes nothing (`not_found`), nor does a failed answer (`not_reached`). Until the pages reach the newest (`newer`), the chat is
  away from its end: what arrives is counted as unread but not shown, nothing is marked read, and
  sending opens the end again. Messages not sent yet wait aside (`unsettled`) while the list is
  replaced: only this list holds them. Pages after a jump are asked by message, not by time, since
  a service may hold nothing between.
- Typing/recording is taken back after 25 s, or when a message of theirs comes; with one
  doing and a message from someone else, that one is taken back too.
- A chat GetChat doesn't know is opened as itself (name: the id before `@`, a group if it ends
  in `@g.us`).
- GetChat answers a chat it doesn't know with an empty `id`: that chat is `missing`. A GetChat
  that fails (a timeout, a busy daemon) is not one: the conversation opens on the same stand-in
  name without `missing`, its messages load, and GetChat is asked again after 2 s, then twice as
  long each time up to 60 s, until an answer replaces the stand-in chat. An answer that comes while the
  conversation waits for its service (the daemon left meanwhile) is dropped: it opens nothing.
- A GetChat answered with another `id` (a person asked by an id their chat isn't kept under: a
  Slack user, a WhatsApp number) opens nothing: the chat state says `moved_to` that id and the
  ui opens it instead, so the person's messages are never asked under the wrong id.
- The chat state's `calls`: an app with calls, in a chat that isn't a group.
- A ChatChanged of an open chat asks its pins 400 ms later, once,
  however often it changes meanwhile.

## Replies (Slack's threads; conversations.rs, thread/, replies_rows.rs)

- A message's replies are a conversation of their own, keyed by (service, chat, parent), on the
  same Thread as a chat: one machinery for paging, sending, unread and Viewing. "Thread" already
  means a whole conversation here, so the piece under a message is "replies" everywhere.
- ListReplies gives the parent only on the page that reaches the first reply. Until then the head
  comes from an open conversation holding it (its chat, or Threads/Activity rows whose `origin`
  is that chat) or from the parent's next Message (each new reply sends it again with its
  summary). The replies' unread count is the parent's `unread_replies`, not the chat's.
- Activity has no parent: the daemon reports typing only for what is on screen (Viewing,
  ViewingReplies), so it shows in the chat and its open replies alike.
- A listed-elsewhere message (`origin` set) stays in its own list whatever its `parent`; picking
  it is the ui's, from `opens`.
- Slack channel ids start with C or G and are upper case letters and digits after that;
  WhatsApp's carry an `@` and Telegram's are numbers, so a mention's id says it is a channel and
  is drawn `#name`.
- A custom emoji is an `<img>` 18 px square: RichText takes pixels only, and 18 is the body
  line at zoom 1. It counts as a word for the spaces around it.
- Busy channels stay out of All, For you and the peek (decided 2026-11-18): a
  channel shows there while it is for you, marked, `loud` (the daemon's flag for a channel
  whose Slack notification setting is "every message") with something unread, or has new
  replies in a followed thread (`replies_unread`). Its `unread` alone doesn't count: the daemon
  counts every channel message there, and only its own `Unread` property leaves quiet channels
  out. The Threads, Activity and Scheduled rows never leave their account's own view (decided
  2026-11-19: All stays conversations).
- Workspaces is asked as a Slack account enters "sign-in" and each time the window shows (it
  reads Zen's files and fetches icons), and, while one found none and the window shows, again
  every 10 s (a sign-in may be happening in Zen); the Accounts page's "Try again" is
  `inbox.reload` of `inbox.accounts`.
- The daemon keeps one ViewingReplies pair, like one Viewing chat: when one open replies closes
  and another of that service is still attended, that one is told again.
- Named links, custom emoji and `#channel` mentions are found only as whole words and never
  inside an entity or a tag of the escaped text; each named link takes one occurrence (the
  first one not taken, in order), since Slack's text names each link where it stands. `@`
  mentions keep today's rule (any `@`), which the goldens hold.

## Threads in All, the account order and shortcuts (new_replies.rs, order.rs)

- A chat's new replies (`replies_unread`, `replies_ts`, `replies_line`, `replies_parent`, from
  the daemon) change it only in lists that mix accounts (All, For you, the peek): its count
  adds them, it sorts by the newer of its own time and the reply's, and only when the reply is
  the newer does it carry `thread_line` and `opens`. The chat dict is changed before it enters
  the list (its `ts` and `unread` are the shown ones), so ChatList's rules stay the golden
  ones. A chat with new replies is for you in every view, the account's own included.
- `order` in inbox.json is the order of accounts; accounts it doesn't name follow by name
  (the order before there was one). `inbox.order` puts the named ones first and keeps the rest
  after them in their old order, so reordering the connected accounts in the switcher doesn't
  lose where a signed-out one stood. Everything listing accounts follows it: the switcher, the
  Accounts page, `inbox.services`, the bar's tooltip, `inbox.recent`, the status strip's
  services. A removed account leaves the order.
- Shortcut keys (`key`) count view lines, not accounts: For you, All, then the connected
  accounts in order, so an account that isn't connected has none and the others close up.

## WhatsApp Status (status.rs)

Telegram's stories come the same way (the daemon makes them messages of `status@broadcast`), so
the strip is one for both; only `text_posts` differs (Telegram has no text-only stories).
The day's posts are the messages of `status@broadcast` (ListMessages for 400, then its Message
and Deleted signals), with MutedStatuses and each poster's name and picture from GetChat, asked
once a person. A post lasts 24 h. A post's status below 3 (read) is unseen. people(): yours
first (one per service), then whoever has something unseen, the latest first, then the rest;
whoever is muted last. Posts tie-break by id, then by the order they came.

## Availability (watching.rs, chat_marks.rs, availability.rs)

- Rule: presence is fetched only while the Inbox is open and only for people on
  screen. On screen means: the `person` of every row of a followed `inbox.chats/...` list, of
  every followed conversation, and the members (the first 100 of the last `chat_info`) of each
  followed `inbox.chat_marks/SVC/CHAT`, which the ui follows only while the details pane shows.
  The ui follows lists only while it shows them, so "the window and the peek closed" is
  "nothing followed". The set is worked out after every event of the loop (cheap, and nothing
  for apps without `availability`); a change is told 1 s later as Watch(set), `Watch([])` once
  it empties, then Availability() for the people newly watched, in one task so the daemon hears
  them in that order. A daemon's new owner starts from nothing.
- The daemon sends `Availability(person, dict)` for watched people, you and one-to-one chats'
  people, and never re-sends the chat for it, so rows and states overlay what is known
  (signals, then Availability() answers, which never replace a signal's news) on the chat's own
  flat fields. What is known is kept only for the people watched.
- `chat_info` is an answer, not a topic, so its members' marks are what was known when it
  answered and `inbox.chat_marks` carries them live. A custom status emoji is drawn from its
  file only: one without its picture yet shows nothing, not its `:name:`.
- A status or a pause past its `until` shows nothing even before the daemon clears it; one
  timer, for the soonest end of anything shown, publishes rows and states again.

## Your own status (me.rs)

- `Me` (a property) for an app with `availability`; `{}` from the others. `inbox.me/SVC` is
  published again every minute while followed: a pause or a status can run out meanwhile.
- "Today" and "This week" (`ends`) are worked out as `inbox.set_status` comes, not from the
  seconds the pill showed, which may be minutes old.
- A choice whose emoji is `:name:` (a recent custom one) gets its picture from EmojiFile, asked
  again on the service's `History("")` while it is missing (the daemon fetches it, then says
  `History("")`, as for a message's emoji).

## The DND ask (pauses.rs, pause_ask.rs)

- DND comes from the `notify` state (`dnd`, `dnd_from`), followed in the hub (before DND is first
  read) rather than told, so a restart of either module loses nothing. `dnd_from` "saved" is DND
  read back from its file as notify starts: it never asks (else every core start under DND
  would), it only pauses the remembered ones. Until notify has published, DND is unknown and no
  pause is made, renewed or resumed: a core restarted under DND keeps the ones it made.
- Ours (`pauses::Ours`: the `until` core set, whether `Me.paused_until` has shown it, whether
  it was given up) are kept in inbox.json (`paused_for_dnd`) beside the remembered answers
  (`pause_with_dnd`), so a core restarted meanwhile still undoes them. A pause is given up once
  Slack shows it changed: longer, shorter or resumed after core saw its own value. Before
  `Me` shows it, an older value or 0 is the account catching up; 0 at or after its end is a
  lapse, still ours. Monotonic timers stop in suspend, so renewal goes by the wall clock (12 h
  before `until`), looked at again on every change of the account (it reconnects after a
  resume) and at start. A renewal that fails leaves the running pause ours and is tried again
  after 10 minutes.
- DND off resumes every pause still ours (PauseNotifications(0)); one being made right then
  is resumed once its answer comes. One whose account isn't there stays until it is. Given-up
  ones are dropped as someone turns DND on, so they never keep a remembered "pause" from being made.
  Removing an account forgets its answer, its pause and what was known of it.
- The toast is notify's own note (`notify.post` with `actions` and `answer_to`, which only a
  module may pass): its action comes back as `inbox.pause_toast {id, key}`, refused from any
  client. Closing it without an action leaves the ask open until DND goes off, which takes the
  note away.
- saved.rs has one writer task: every change replaces the snapshot it will write next, each
  write through its own temporary file.
