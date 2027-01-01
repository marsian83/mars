# mars-inbox

The messaging daemons behind the shell's inbox: one small process per account, each
keeping its own connection, storing its chats, sending its notifications, ringing for
its calls, and offering the same interface on the session bus. The shell (the bar's
count, the peek panel, the Inbox window, the call card: `src/mars-shell`,
`panels/inbox`) only shows what they report, so it never learns a protocol, and a daemon
works whether or not anything is open.

WhatsApp is the service there is. It runs as a linked device, like WhatsApp Web, on
[whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) (pinned to a commit in
Cargo.toml). That is an unofficial client: WhatsApp's terms don't allow one, and an
account can be restricted for using one. Linking is the consent, per person and per
machine; nothing here links by itself.

Telegram is the second. It signs in as a desktop device by QR code (and the account's
two-step password, if it has one) on [grammers](https://codeberg.org/Lonami/grammers)
0.12, pure Rust MTProto. Telegram welcomes other clients; each needs its own api_id and
api_hash (my.telegram.org), which are in `telegram-app`.

Gmail is the third: plain IMAP and SMTP with an app password (Google offers them to accounts
with 2-Step Verification), so no Google Cloud project and no sign-in that runs out. The
address and app password are typed into the Inbox's Accounts page and kept in the state
folder, readable by you alone.

Slack is the fourth, one workspace per account. It signs in with the session Zen already has
(the `d` cookie and the web client's token, read from copies of Zen's profile databases; no
browser runs) and speaks Slack's web API and socket as the web client does. That is an
unofficial client too, and a workspace's admins can see it; it asks Slack for as little as
it can (one limiter, capped pages, people fetched as needed) and stops at once when Slack
ends the session.

## Running

```
mars-inbox whatsapp        the WhatsApp daemon (in a terminal it draws the code to scan)
mars-inbox telegram        the Telegram daemon (its QR code is the bus's PairingCode)
mars-inbox gmail           the Gmail daemon (waits in State "sign-in" until SignIn is called)
mars-inbox slack           the Slack daemon (waits in State "sign-in" until ChooseWorkspace is called)
mars-inbox whatsapp2       a second WhatsApp account (`org.mars.Inbox.WhatsApp2`); a third is whatsapp3
```

Each account keeps its own folders (named as it is run: `whatsapp2`), bus name, call
video pipes and echo canceller, so two accounts of one app run side by side.

Normally it is `mars-inbox@whatsapp.service` (or `@telegram`) (mars/.config/systemd/user), which nothing
enables by default: adding the account in the Inbox window does, and removing it there
signs out and disables it. `setup.sh` runs `install.sh` detached: `make install` (cargo,
release) into `$MARS_PREFIX/bin/mars-inbox` (a package: `make install PREFIX=/usr DESTDIR=...`), minutes the first time and nothing when the
source didn't change; daemons that are running move onto the new binary.

A second daemon for the same service takes the bus name and the first steps down, so
starting the unit while one runs by hand is safe.

Exit codes the unit doesn't restart on: 3, signed out (the phone unlinked us, or Remove
in the Inbox window: the session's keys are deleted and the unit disabled); 4, nobody
scanned the code.

## Where things live

```
~/.local/state/mars/inbox/whatsapp/whatsapp.db   the linked session (keys): never copy it between machines
~/.local/state/mars/inbox/whatsapp/inbox.db      chats, messages, names (SQLite)
~/.cache/mars/inbox/whatsapp/pictures/           people's and groups' pictures (a week, then fetched again)
~/.cache/mars/inbox/whatsapp/media/              photos and files you opened, and small photos as they arrive
~/.local/state/mars/inbox/telegram/session.db    Telegram's signed-in session (keys, update state)
~/.local/state/mars/inbox/telegram/inbox.db      its chats and messages: the same store
~/.cache/mars/inbox/telegram/{pictures,media}/   as WhatsApp's
~/.local/state/mars/inbox/gmail/login           the address and app password (mode 0600)
~/.local/state/mars/inbox/gmail/inbox.db         threads and mails: the same store
~/.cache/mars/inbox/gmail/media/                 attachments and originals opened, a folder per mail
~/.local/state/mars/inbox/slack/session.json     the chosen workspace's token and cookie (mode 0600)
~/.local/state/mars/inbox/slack/inbox.db         its chats and messages: the same store
~/.local/state/mars/inbox/slack/people.json      the workspace's people as last fetched
~/.local/state/mars/inbox/slack/statuses.json    the custom statuses you set here last, to offer again
~/.cache/mars/inbox/slack/{pictures,media,emoji,teams}/   pictures, files opened, the workspace's emoji, icons
$XDG_RUNTIME_DIR/mars-inbox/whatsapp/            a call's video pipes, for the shell to play
~/.cache/mars/inbox-target/                      the build tree (~1.7 GB; safe to delete)
```

## The interface: `org.mars.Inbox1`

`org.mars.Inbox.<Service>` at `/org/mars/Inbox`. Chats and messages are dicts (`a{sv}`).

| | |
|---|---|
| properties | `State` (starting, pairing, connecting, connected, logged-out), `PairingCode` (to draw as a QR code), `Account`, `Unread` (chats, not messages), `Call` |
| chats | `ListChats(limit, search)` (pinned first), `GetChat(id)`, `ListArchived(limit)`: id, name, about, group, unread, ts, last, muted, archived, pinned, marked, mentioned (something unread names you or answers you; such a chat counts in `Unread` even muted), expiration (disappearing messages: s, 0 off), picture. A search also finds contacts and groups with no messages yet and a typed phone number as a chat to start. A person with a chat is listed once, as that chat (a Slack DM is found by its person's name). `GetChat` of a person's other id (a number whose chat is kept under the hidden id, a Slack user with a DM) answers with that chat, its own `id`; it names a contact with no chat as a search does, under any of their ids; a chat it knows nothing of comes back with an empty `id`. `name` is WhatsApp's: the name you saved, else the number, else "~ their own name" (`about` holds that beside a number) |
| groups | `Members(chat) -> [(id, name)]`: whom a message can mention. A mention goes in the text as WhatsApp writes it, "@" and the first part of the id; `Send` tags the members it names |
| details | `ChatInfo(chat)`: a person's about, number, full picture, business, blocked; a group's description, when and by whom it was made, members as (id, name, role, picture), whether you're an admin, announce, locked; both expiration (left out by a service with no disappearing messages). `Block(chat, blocked)`, `Leave(chat)`, `InviteLink(chat, reset) -> link`, `SetExpiration(chat, s)` (0, a day, 7 or 90 days), `ChangeMember(chat, member, what)` ("remove", "admin", "member"), `DescribeGroup(chat, subject, description)` |
| chat settings | `Pin(chat, pinned)`, `MuteChat(chat, until)` (s; 0 unmutes, -1 for ever), `Archive(chat, archived)`, `MarkUnread(chat)`: sent as WhatsApp chat settings, so the phone follows |
| messages | `ListMessages(chat, before, limit)`: id, sender, name, me, ts, kind, text, quoted (what it answers, as one line, kept with it so it stays when that one goes), quoted_id (that one's id in this chat; empty for a Status or another chat), status, media, reactions, edited, mentions and mention_ids (the names its text now holds as "@Alice", where WhatsApp's text had "@" and digits, and whom each means: to set apart and to open), for_you (it names you, or everyone), and for a photo, video or sticker width, height and thumb (the small preview that came with it, as a file); seconds (a video's or voice message's length), size (bytes), gif (a video sent as one: silent, looping), animated (a sticker that moves), poster (a fetched video's first frame; a link preview's large picture), streams (it came with what checks it as it comes, so it can play before it is whole). Besides its text: a link's preview (url, title, description, thumb), a place (title, description, latitude, longitude, url), a contact card (title, people: "name\tnumber\twhatsapp id"), a document (title: its name, mime, pages), a poll (title: the question, options, votes, chosen: yours, voters: who chose each option, the newest first, as (name, picture), selectable: 0 any number). A file's text is what it is, then its caption after ": " when it has one ("Photo", "Photo: the hills", "report.pdf: see page 2"), the same on every service. kind "notice" is a line about the chat (a timer, a pin). `ListAround(chat, message, before, after)`: that message with up to so many on each side, oldest first (fewer: nothing more that way; without the message itself: it isn't there); Telegram asks its servers when they aren't kept. `MoreHistory(chat)` asks the phone for older ones; `Search(chat, query, limit) -> [(chat, message)]` (chat empty: every chat); `Pins(chat) -> [(id, line)]` |
| doing | `Send(chat, text, reply_to) -> id` (with a link's preview, made here as the phone makes one), `SendText(chat, text, reply_to, preview) -> id`, `ReplyPrivately(chat, text, group, message, preview) -> id` (WhatsApp: an answer in the sender's own chat that quotes the group's message), `LinkPreview(url)` (the preview a link would go with, made once and kept a while: show it while typing), `SendPoll(chat, question, options, selectable) -> id`, `SendContact(chat, person) -> id` (a person's card, as a vCard with their WhatsApp number), `SendPlace(chat, latitude, longitude, name, address) -> id`, `MessageInfo(chat, message) -> [(id, name, delivered, read, played)]` (each person's receipts for one of ours, kept as they come; a group's ticks turn read once all its members have), `Vote(chat, poll, options)` (none: takes the vote back), `PinMessage(chat, message, s)` (a day, 7 or 30 days; 0 unpins), `Played(chat, message)` (a voice message of theirs was played), `SendFile(chat, path, caption) -> id`, `React(chat, message, emoji)`, `Edit(chat, message, text)`, `Delete(chat, message, for_everyone)`, `Forward(chat, message, to) -> id`, `Typing(chat, what)` ("typing", "recording", ""), `Record(chat)` then `StopRecording(send) -> id` (a voice message), `MarkRead(chat)`, `Viewing(chat)` (on screen: no notification for it; repeat it while it is), `Media(chat, message) -> file` (streamed to disk, told by `Progress`; the message is announced again once it has its file), `Stream(chat, message) -> (file, whole, checked)` (a video to play as it comes: returns at once with where its file grows; `Checked` says how far may be played), `CancelMedia(chat, message)` (stops a Media or Stream fetch under way: everyone waiting is answered "stopped", and no half file stays), `Logout()` |
| calls | `StartCall(chat)`, `StartVideoCall(chat)`, `Answer()` (a video call with the camera on), `HangUp()` (declines one that rings), `Mute(muted)`, `Camera(on)` (a voice call becomes a video call; asked for while the camera key has it switched off, it waits and comes on with the key, and the key switches it off mid-call: the other side is told our camera stopped, then resumed), `ShareScreen(on)` (a screen or a window, chosen in the desktop's ScreenCast picker, sent in the camera's place; stopping brings the camera back if it was on). `Call` carries camera (asked for, on or waiting), sharing, camera_note ("off": switched off with the camera key; "silent": no picture came), their_video, turned (their picture's quarter turns, counted counterclockwise as WhatsApp writes them) and video_in / video_out: pipes of H.264 as it travels, theirs and yours, for the shell to decode. Group calls: `StartCall`/`StartVideoCall` on a group rings the whole group; a group's call rings here too and is answered the same way. `RaiseHand(raised)`, `CallReact(emoji)` (a moment, for everyone), `AddToCall(person)` (invites them; a call between two becomes a group call; someone in it who isn't on is rung again). `Call` then carries group, people [(id, name, state, hand, picture)] (a call that began between two is named after everyone in it once it is a group's), hand (yours) and pictures [(id, pipe, quarter turns)]: one pipe each, four at most |
| Status | Posts are messages of the chat `status@broadcast` (in no chat list): `ListMessages`, `Message`, `Deleted`, `Media` as any chat's, a text post's `background` ("#rrggbb") and `font`; status 3 once seen. Kept a day. `ViewStatus(id)` (seen here; they're told unless your read receipts are off), `PostStatus(text, background) -> id` (0xRRGGBB), `PostStatusFile(path, caption) -> id` (a photo or a video), `DeleteStatus(id)`; who saw yours: `MessageInfo("status@broadcast", id)`. Posts go to whom your phone's Status privacy says (all contacts, all but some, only some). Telegram's stories are the same rows: ids "<poster>:<story>", a photo or video (`PostStatusFile`; `PostStatus` with a colour is refused), posted to your contacts, and `MuteStatus(sender, muted)` / `MutedStatuses()` hide a poster's |
| mail | State "sign-in" (no account, or Google refused the saved password; `PairingCode` is the address last used) until `SignIn(address, password)` works (its error says what to change). A thread is a chat of kind "mail": its subject as its name, `stranger` outside Primary (listed, not counted, not notified), `archived` once it left the inbox. A thread also has `labels` (the account's own, by name), `draft` (its unsent answer's text) and `attached` (a mail of it came with attachments); one that is only a draft so far is of kind "mail-draft" (in Drafts, not the inbox). A mail is a message of kind "mail": its id the Message-ID, `title` the subject, `text` the plain body above its quote (else the HTML as text), `html` the HTML above its quote cleaned down to what Qt's rich text draws (no images, no styles, links to the web and to mail only), `quote` and `quote_html` the quoted history cut off below ("" for none), `to` and `cc` ("Name <address>"), `attachments` [(name, type, bytes)]. `Folders()` (Starred, Sent, Drafts, Important, then the labels, ids from 1000), `ListFolder(folder, limit)` and `FindChats(query, limit)` (Gmail's own search) bring threads in shallow (their newest found mail; whole once opened, then `History(chat)`). `Label(chat, label, on)`, `Draft(chat)`, `SaveDraft(chat, message, everyone, to, cc, bcc, subject, text, files) -> chat`, `DropDraft(chat)`, `Compose(to, cc, bcc, subject, text, files, chat) -> chat`, `People(query, limit) -> [(name, address)]`. `Reply(chat, message, text, everyone, files) -> id` (to the sender, Reply-To honoured, or to everyone but you; the original quoted below), `Attachment(chat, message, index) -> file`, `Original(chat, message) -> file` (the mail as sent, as a page, scripts blocked). `Send`/`SendFile` are a Reply to the newest mail. `MarkRead`, `MarkUnread`, `Archive`, `Star` (one mail), `Delete` (one mail, to the bin) change Gmail itself |
| replies | A message's replies are messages with `parent` (its id; `in_chat` when sent to the chat too). ListMessages leaves them out but those; a message with replies has `replies` (how many), `repliers` [(name, picture)], `last_reply`, `following`, `unread_replies`. `ListReplies(chat, parent, before, limit)` (oldest first; the message itself first once the page reaches its first reply), `SendReply(chat, parent, text, in_chat) -> id`, `SendReplyFile(chat, parent, path, caption, in_chat) -> id`, `MarkRepliesRead(chat, parent)`, `Follow(chat, parent, on)`, `ViewingReplies(chat, parent)` ("" for none). A reply comes as `Message` with its `parent`, and its parent again with the new count |
| Slack | State "sign-in" while no workspace is chosen (or Slack ended the session and Zen has none for it): `Workspaces() -> [(id, name, domain, icon)]`, `ChooseWorkspace(id)`. `Title` and `Picture` are the workspace's name and icon. Chats of kind "channel", "private", "dm" (`person` its user), "group-dm" (`loud`: it counts every message, as a chat set to every message does); `~threads` (the replies you follow) and `~activity` (mentions, replies and reactions to yours: rows with `origin`, `origin_name`, `activity`) pinned first. Messages also carry `links` [(words, address)], `emoji` [(":name:", picture)] (the workspace's own), `yours` (every emoji you reacted with); mentions read as "@Name", "#channel", "@here" (`mention_ids` "U…", "C…", "!here"); one is sent as "@" and the id. `Reactors(chat, message) -> [(emoji, [names])]`. `Folders()` are the sidebar's sections. A reply's notification clicked: `Open(chat)`, then `OpenReplies(chat, parent)`. `Browse(query, limit) -> [chat]` (public channels you aren't in, their `about` the purpose), `Join(chat)`, `Leave(chat)`, `CreateChannel(name, private, about) -> chat`; `DescribeGroup` renames a channel and sets its topic, `ChangeMember(chat, person, "add")` invites. `ScheduleSend(chat, parent, text, at) -> id` and `Reschedule(id, at)` (at or before now: it goes now; refused for one with files); scheduled messages are the rows of the chat `~scheduled`, each with `scheduled` (when it goes), and `Edit`/`Delete` change or drop them. `HuddleLink(chat) -> address` (where the chat's huddle opens in the browser). `RecordReply(chat, parent, in_chat)` starts an audio clip among replies (`StopRecording` sends it). Chats also carry `replies_unread`, `replies_ts`, `replies_line` and `replies_parent` (the newest followed reply that is unread), `huddle` (one is on) and `org` (a Slack Connect chat's other company); messages carry `org` (the sender's company, where it isn't yours), `scheduled`, `clip` (an audio or video clip) and `transcript` (the words Slack heard in it). `Star` is Save for later; `PinMessage` and `Pins` are Slack's pins; `Search` and `FindChats` ask Slack's own search as well |
| availability | `Watch(people)`: whose availability is on screen ([] once nothing is); only then does the service ask for it. `Availability(people) -> {person: {presence ("active", "away", ""), paused, huddling, status_emoji (a character, or ":name:" with its picture `status_emoji_file`), status_text, status_until}}`, and the `Availability(person, availability)` signal while anyone is watched (for the people watched and you). A one-to-one chat (`person` set) carries its person's the same, flat; a message carries `sender_emoji` (a custom one's picture in `emoji`). `Me` (property): `{name, picture, presence, away_by_hand, paused_until, emoji, emoji_file, text, until}`, {} for a service without one. `SetPresence(away)` (false: active whenever you use the laptop), `PauseNotifications(minutes)` (0 resumes), `SetStatus(emoji, text, until)` (both empty clears it), `StatusChoices() -> [(emoji, text, when it clears in words, seconds)]`, `EmojiFile(name) -> file` (a custom emoji's picture, "" until fetched) |
| signals | `Availability(person, availability)` (see availability), `Progress(chat, message, done, total)` (bytes of a fetch so far; 0 of 0: it stopped, failed), `Checked(chat, message, upto)` (bytes from its start checked against the video's sidecar), `Message(chat, message)` (new, or the same id again when it changed), `ChatChanged(chat)`, `Status(chat, message, status)`, `Deleted(chat, message)`, `History(chat)`, `Open(chat)` (a notification was clicked), `Activity(chat, {parent, person, name, what, picture})` (someone is typing or recording, or stopped: `name` and `picture` empty where not known, `parent` the message whose replies it is among), `Presence(chat, online, last_seen)` (the person of the chat on screen), `CallReaction(who, emoji)` (someone in a group call reacted) |

`busctl --user introspect org.mars.Inbox.WhatsApp /org/mars/Inbox` shows it live.

## Source

```
src/main.rs            the command line; where state and cache live
src/audio.rs           the microphone and speakers as a call wants them (pw-record, pacat), the echo canceller; the ring
src/chat_notes.rs      a chat's notification: one per chat, its buttons, a reply typed into it
src/notify.rs          desktop notifications
src/screen.rs          a screen or window to share in a call, chosen through the ScreenCast portal
src/voice.rs           the recorder the voice messages use (ffmpeg, Opus), and its waveform
src/mime.rs            a file's type, from how it starts
src/lock.rs            locking a mutex
src/clock.rs           seconds since the epoch, and Durations as the services count them
src/bus/               the interface, and Backend: what a service implements
src/store/             chats, messages, names on disk; its tests are in store/tests/
src/whatsapp/          the WhatsApp daemon: session, state, what the shell can ask of it
src/whatsapp/incoming/ messages, receipts, history, what other devices changed
src/whatsapp/media/    pictures, and a message's photo or file, fetched into the cache
src/whatsapp/calls/    calls: voice, video, groups (who's in it, hands, reactions, adding someone)
src/whatsapp/video/    a call's video: the camera or a shared screen out, theirs in, piped to the shell
src/gmail/             the Gmail daemon: signing in, the two connections, mail, drafts, labels, search
src/gmail/imap/        IMAP to All Mail, with Gmail's thread ids, labels and searches
src/gmail/sync/        threads into the store: the newest at first, then what changed (CONDSTORE)
src/slack/             the Slack daemon: the workspace chosen, the session, replies, files, search
src/slack/api/         Slack's web API as the browser calls it, behind one limiter; files in and out
src/slack/sync/        chats, counts, sections, emoji and history into the store
src/slack/events/      what the socket says, into the store and onto the bus
src/slack/text/        Slack's formatting to the shell's marks and back; mentions, links, emoji
src/slack/people/      people fetched as they're needed, and their pictures
src/slack/availability/ active or away, paused, huddles, statuses: for the people on screen only
src/telegram/          the Telegram daemon: sign-in, session, chats, updates, what the shell can ask of it
src/telegram/format/   bold, italic, struck, code both ways (entities and marks); mentions
src/telegram/stories/  stories: listed, seen, posted, deleted; kept as the Status chat's messages
telegram-app           this client's api_id and api_hash
```

`make test` runs the unit tests (no account, no network).

## What WhatsApp does here, and doesn't yet

Does: one-to-one and group messages with names from the phone's address book; photos,
stickers and GIFs (small ones fetched as they arrive, others when opened), and voice notes,
videos and documents when opened, streamed to disk with progress (a video's first frame
made into its poster with ffmpeg); a video that came with a streaming sidecar plays as it
comes, each 64 KiB checked before the shell may play it; photos and videos sent go with
their shape, length and a preview (ffprobe, ffmpeg), and without whatsapp-rust's sidecar,
whose windows are laid out unlike WhatsApp's (theirs: each window starts with the 16
bytes before it, the IV for the first; whatsapp-rust's ends with the 16 after it); replies shown with what they answer; edits and deletions; read
state both ways (read here clears the phone, read on the phone clears here); mutes and
archives as set on the phone; delivered and read ticks; sending photos, videos and files; replies and reactions, yours and theirs; older messages fetched from the
phone on scrolling up; voice calls one to one, both ways; changing your own message
(15 minutes), deleting for everyone or for you, forwarding; voice messages recorded and
sent; who is typing, and whether the person of the open chat is online; mentions, read
as names and sent as WhatsApp's, and one that names you or answers you in a group
notifies (and counts) even while the group is muted; polls (asked, voted in, counted);
link previews both ways (made here for links sent, with the large picture phones show);
places, contact cards and documents shown as what they are; view-once messages and album
photos; a chat's details (about, members and their roles, invite link, block, leave, an
admin's changes); disappearing messages (set, shown, and kept to by what's sent); pinned
messages; searching a chat; played receipts for voice messages; media gone from the server
asked of the phone again (on opening it; a photo or sticker on screen, once by itself); video calls one to one (the camera through PipeWire, OpenH264);
echo cancelling on calls (PipeWire's, WebRTC's canceller, loaded for the call; the call's own streams open on it, the session's defaults untouched, so an equaliser like EasyEffects stays wired as it was; MARS_INBOX_ECHO_CANCEL=off leaves it out); sharing contacts and places; message info.

It is online only while a chat is on screen here (WhatsApp tells a device about others
only while it is, and takes the messages' attention from the phone while it is); the
rest of the time the phone keeps getting its own notifications. An account that hides
its own "last seen and online" is shown nobody else's: WhatsApp's rule, not ours.

History: linking asks the phone for a year of every chat (as WhatsApp's desktop program
does). A store made after the link holds only what came since,
and what `MoreHistory` fetched; unlinking and linking again fills it.

Doesn't yet: stickers as pictures in the list preview; channels, communities, events; "@all" as a mention of everyone;
making groups.

## What Telegram does here, and doesn't yet

Ids: a chat is its Bot API id as text (people positive, small groups negative, channels
and supergroups `-100…`); a message is its number. Telegram keeps every chat's history
on its servers, so the store holds each chat's last message, the newest 50 of the 20
chats on top, and whatever was opened or scrolled to (`Viewing`, `MoreHistory`).

Does: sign-in by QR (with the two-step password), the whole chat list with unread counts,
mutes, pins, archive and marked unread both ways; texts with their styles (bold, italic,
struck, code; underline and spoilers plain), replies, photos, albums, stickers, GIFs, videos,
voice notes, documents, contacts, places and polls shown; small photos and stickers fetched
as they arrive, the rest when opened, with progress; sending texts (styled as typed),
replies, photos, files, voice messages, contacts, places and polls, with a link's preview;
mentions sent as Telegram's (the name, linked to them); edit, delete (for everyone, or for
you outside channels), forward, react, vote; read state both ways and read ticks; typing
both ways; notifications with Reply (typed into the notification where its server takes
inline replies, else it opens the chat), Mark as read and a code's Copy. Bots: their inline and
keyboard buttons, pressed here (an answer shown, a link opened, the label sent). Channels:
a post's views; one you can't post in has Mute instead of a field. Forums: the topics over
the conversation, each with its own messages, what's sent going into the one shown.
Stories: others' and yours, as the Status chat's messages (a photo or video; seen here, posted to your contacts, posters muted). Folders: the account's own, as choices over its chat list. A chat's details (about,
members and their roles, invite link, block, leave, auto-delete, an admin's changes),
pinned messages (as they change, here or elsewhere), searching a chat or all of them,
"@name" and t.me links found as a chat to start, starring (kept here). The bar counts
one-to-one chats with contacts, and groups only where you're named (or marked unread):
Telegram's own count is mostly big groups, bots and "joined Telegram" notices.

Doesn't yet: calls (the phone; Telegram's need tgcalls), text stories on a colour, secret chats (only on
the device that made them, as in Telegram's own desktop program), sticker and GIF pickers,
scheduled and silent sends, bots' mini apps and payments (a sentence says to use the phone).

## What Gmail does here, and doesn't yet

Ids: a thread is Gmail's thread id (X-GM-THRID, decimal); a mail is its Message-ID (Gmail's
own id, `gmail-N`, for an old mail sent without one). The first look keeps the newest 100
inbox threads, each whole (your answers from Sent too); after that one connection waits in
IDLE on All Mail and the other asks what changed since the last look (CONDSTORE), so a mail
read, starred or archived on the phone follows here.

Does: the inbox's threads with unread counts, Primary told apart (only it counts and
notifies), mails with their HTML as rich text and their attachments, the quoted history
folded away under a mail's own words, answers and answers to everyone with files, new mails
(addresses suggested from kept mail and the sent mail of the last 2000), drafts kept in
Gmail (so the phone and the web have them, and theirs show here), labels as folders (put on
and taken off), Gmail's own search, mark read and unread, archive, star, delete to the bin,
notifications with Reply typed into them.

A search or a folder brings its threads in shallow: the newest found mail of each (its
first 64 KB), in four exchanges whatever the count; a thread is looked at whole (about four
exchanges) when it's opened. Mails kept before the quote was cut are read again once, a
few dozen per exchange, in the background.

Doesn't yet: creating labels, pictures of senders, other mail providers.

## What Slack does here, and doesn't yet

Ids: a chat is Slack's channel id (C…, G…, D…); a message is its `ts` ("1700000000.000100").
The first connect asks Slack for the workspace once (`client.userBoot`, `client.counts`, the
sidebar's sections, the emoji) and the newest 30 messages of up to 15 chats with something
unread; other chats are fetched when opened, older pages as they're scrolled to. After a
reconnect that wasn't quick, only the chats whose newest message moved, at most 20.

Does: channels you joined, DMs and group DMs, with unread as Slack counts it (DMs, mentions,
keywords, followed replies count and notify; other channel messages only make a chat unread;
each chat's own notification setting and mute decide), sections as folders, messages in and
out with Slack's formatting, mentions, named links and the workspace's emoji, files (sent and
opened), edits, deletions, reactions (several each), replies (fetched, answered, also sent to
the channel, followed, read both ways), the Threads and Activity rows, read state both ways,
mark unread, typing both ways (shown for the chat or replies on screen), notifications whose
Reply answers where the message was.

Also: browsing the public channels you aren't in, joining and leaving, making a channel,
renaming it, setting its topic, inviting someone; "@here", "@channel" and the workspace's user
groups in "@"; scheduled messages, which Slack's web client keeps as drafts with a time
(`drafts.create` with `date_scheduled`; a session's token may not use `chat.scheduleMessage`),
listed in `~scheduled`, moved, rewritten, dropped or sent at once; Slack's search (the 20
newest matches, brought into the store before it is searched); pins and Save for later;
audio clips, heard in the message and recorded here (a clip's transcript shown where Slack
has one); link and message previews; Slack Connect, other companies' people and channels
marked with the company's name; huddles shown as going on, joined by opening the huddle's
address in the browser, as Slack's web client has it.

Availability is asked for only while the shell watches someone (`Watch`), and only of them:
`presence_sub` names exactly the people watched and you (at most 500, again on each
connection; nobody once Watch is []), `dnd.teamInfo` asks the newly watched's pauses (100 a
call, again after half an hour at the soonest, after 5 minutes when it failed, never again
when Slack refuses it; `dnd_updated_user` keeps them), and custom statuses and huddles come
with the people (`users.info`, `user_change`, `user_status_changed`, `user_huddle_changed`;
an event's partial user changes only what it carries). A status, pause or huddle whose time
runs out is cleared here, unasked. Someone who leaves the watch is forgotten. Yours (`Me`) is asked once connected (`users.getPresence`, and
`dnd.info` unless userBoot said) and after a long time away; then `manual_presence_change`
and `dnd_updated` keep it. Setting it: `users.setPresence` (away, or `auto`),
`dnd.setSnooze`/`dnd.endSnooze` (`dnd.endDnd` for a scheduled pause going on),
`users.profile.set`. `StatusChoices` are Slack's own five (In a meeting, Commuting, Out sick,
Vacationing, Working remotely) and then the last five you set here (`statuses.json` in the
state folder).

You look active only while you use the laptop: ext-idle-notify-v1 on the unit's
`WAYLAND_DISPLAY` (its input form where the compositor has it) says when you were idle 5
minutes and when you're back, and you count as here only once input is seen (a second
notification of a second's idleness, dropped at its first `resumed`); while you're here and
not away by hand (as `users.getPresence` said: nothing goes until it has) a `tickle` goes
over the socket at once on coming back and every 4 minutes, and while idle nothing goes, so Slack's
own idle rule turns you away. Without Wayland nothing is ever sent, and `users.setPresence
auto` is never sent on its own (it would undo an away set on the phone).

Doesn't yet: app messages' layout and buttons (Block Kit: an app's message shows its text only),
slash commands, video and screen clips (made here), huddles in the app itself.
