# store: what a service knows, on disk

The daemon keeps the connection; history lives here, so nothing stays in memory to be shown
later. One SQLite file per account, shared by every service.

## Times

`Chat.ts`, `Shown.ts`, pins, receipts and replies are seconds; `muted_until` and the
`now_ms()` clock are milliseconds (`muted_until` 0 not muted, -1 until unmuted); votes keep
milliseconds in `ts`.

## Unread

- `quiet_groups`: groups count as unread only when they name you or are marked by hand
  (Telegram: big groups and channels are mostly read in passing). WhatsApp counts every
  unmuted one. A chat with `loud` set counts every message even then.
- A chat that names you (`mentioned`) counts as unread even while muted. A stranger (not among
  your contacts, or a bot; a mail thread outside Primary) is shown but never counted.
- `set_stranger` only touches a chat that already exists: a group's members are not made
  chats by it.
- `set_last` is for a chat with no message to take its time and line from (a mail that is
  only a draft so far); such a draft thread (`kind` "mail-draft") lists among the drafts, not
  in `archived`.
- `STATUS_CHAT` holds Status posts (theirs and ours) as messages in no chat of the list: no
  last line, nothing unread.
- A "notice" message never counts as unread.

## Reading and writing

- Pages (`messages`, `replies`): a page ends on a second the next page starts with, so ask
  from the oldest shown and skip the ids already held. Replies are left out of a chat, except
  those sent to the chat too (`in_chat`).
- `whole`: how far back a chat's messages are held with none missing, where the service marks
  it (Telegram). `messages` shows none older; `messages_anywhere`, `message` and `search` still
  find the strays below it (an old pin, a match).
- `chats_with`: a service whose deletions name only the message (Telegram, outside channels)
  finds the chats holding that id; `except` skips chats whose id starts with a prefix.
- `merge_chat`: the same person kept under their phone number and under their hidden id.
  Everything moves to `into` (their receipts are `into`'s from then on, the first times kept),
  the newer last line wins, and `from` is remembered as `into`'s alias. A store that never had
  `from` as a chat only carries the name.
- `keep_only`: for a list the service gives whole (scheduled messages): everything else of
  that chat is forgotten.
- `reask`: true only the first time; the sender's phone is asked once per message to upload
  its file again.
- `reread` and `rewrite` replace a message's text and kept form without counting as an edit
  (`edited` stays).
- `status`: a message's status only moves forward (sent, delivered, read), except a failed one
  may be retried. `PLAYED` is a receipt, never a message's status. `SENDING` is what the shell
  shows before a send returns; no service stores it.
- Receipts: delivered, read and played each keep the first time; reading is also getting it,
  playing is also reading. `Receipt` is (id, name, delivered, read, played), seconds, 0 not
  yet.
- Votes: `options` are the chosen options' hashes in hex, comma-separated; an older vote never
  replaces a newer one of the same voter; voter "" is you.
- Reactions: sender "" is you. A reaction to a message not held yet is kept for when it
  arrives.

## Names

- `known!` is SQL over an id: (saved name, the name they gave themselves, the id with their
  number) wherever of a person's two ids they were kept. `Names` is that triple.
- `title` as WhatsApp does: for a chat the saved name, else the number, else their own name
  marked "~ Alice"; for a group's member (`member`) their own name comes before the number.
  Yourself: your name and "(You)", or "You". `Chat.about` shows their own name beside a title
  that is not it (their number), as WhatsApp does.
- `phone`: only India's numbers are spaced ("+91 98765 43210"); the lengths of the rest vary
  by country, so any other stays "+" and its digits.
- `with_names`: WhatsApp writes a mention as "@" and the first part of an id (a person's
  number, their hidden id's digits, a group's) and says whom it means beside the text, which
  the store need not keep: the digits find them. "@all" in a group means everyone. Digits that
  could not be a phone number (over 13 and not a hidden id) are not taken as one. A group of
  yours is found by its digits (a community's, mentioned in another of its groups).
- `last_line` of a chat: who said it, where that is not plain; a notice already says who
  ("You pinned a message").

## Types

- `Chat`, `ChatInfo`, `Shown` are D-Bus dictionaries for the shell; fields marked "the service
  fills it in" (picture, presence, status, attachments, html, to/cc, thumbnails, link
  previews and the like) are never read from the store.
- `Chat.kind`: "group", "channel" (posts), "forum" (topics), "bot", "mail" (a thread); Slack's
  "channel", "private", "dm", "group-dm"; the listings of messages kept elsewhere: "threads"
  (`~threads`), "activity" (`~activity`); empty for a person or a plain chat. `readonly` means
  the shell shows no field.
- `Chat.person`, `org`, `members`: the one person a DM is with where that is not its id
  (Slack), a shared channel's or outside person's company, and a channel's size (0 when not
  told). `chats_by_person` indexes `person` so a search can leave out a person who has a DM and
  `chat_kept_for` can find it.
- `Shown.quoted` is the answered message as one line kept with the answer (it stays when the
  original is deleted); `quoted_id` is its id in this chat, empty when elsewhere (a Status)
  or unknown.
- `Shown.parent`, `in_chat`, `replies`, `repliers`, `unread_replies`: a reply belongs to the
  message it answers (`parent`); the parent carries the count, up to 5 repliers (newest first,
  ids first and `name_repliers` names them), the last reply's time, whether you follow and
  how many you have not read. `origin` and `origin_name` are set only on rows listed outside
  their chat (Threads, Activity).
- `Message.kind`: "text", "image", "video", "voice", "audio", "document", "sticker",
  "location", "contact", "poll", "call"; "notice" for a line about the chat (a setting
  changed). `raw` is the service's own encoding, kept for media fetched later.

## Schema and migrations

- Never edit `SCHEMA`, `FROM_1`, a version number or the order of the steps in
  `migrations.rs`; stores in the field replay them. `--` comments in `SCHEMA` are part of the
  stored text.
- `SCHEMA` is the store as of version 15 (`SCHEMA_VERSION`): a new store replays the steps after
  it, so a later column is added by a step alone.
- A store that already had `chats` replays the steps since its own version; `SCHEMA` (all `IF NOT EXISTS`) runs
  first, so a store carried over from the first version has just got a whole `people` table.
  Each step checks `pragma_table_info` first, so a step is safe to replay.
- Steps 3, 5 and 10 delete the `synced` meta key to ask the service for contacts and pins
  again: the alias between a person's two ids comes with the contacts, pins come with the
  chat settings, and contacts past the event queue's first 256 were lost before 10.
- `people_by_alias` covers only rows with an `alias_of`: a lookup uses it only when its SQL says
  `alias_of != ''` too. Without that it reads every person, and an empty id matches them all. It
  must not cover the empty ones, or SQLite picks it for `alias_of = ''`, which is most rows on
  some services. It is made at every open, and a full disk does not stop the store opening.
