# telegram

## Daemon (`mod.rs`, `tg.rs`, `start.rs`, `updates.rs`, `credentials.rs`)

- Unlike WhatsApp, Telegram keeps every chat whole on its servers and any number of devices
  are equal. We keep the chat list and each chat's newest page and fetch older pages as they
  are read.
- The api_id and api_hash are built in from `telegram-app` beside Cargo.toml (the app
  registered on my.telegram.org); the hash is 32 characters.
- The shell repeats Viewing while a chat is on screen; a chat counts as on screen for 50 s
  after the last one.
- `Store::quiet_groups` is called at start so the bar counts people writing to you, and groups
  only where you are named.
- Start-up order matters: the chat list is fetched before the update stream starts, because
  the stream needs its peers known to fill gaps. The newest pages of the top 20 chats and then
  the pictures (a few a second) load behind the live updates; a picture the shell asks for
  later shows as it lands.
- A store that holds another account's chats is wiped when a different login connects (two
  people's chats must not mix).
- Signed out from another device (RPC 401 or `is_authorized` false): state LoggedOut, a
  critical notification, session and store wiped, exit 3. Exit 4 means nobody scanned the QR
  code within 5 minutes.
- A message of ours that was just sent is kept and shown at once; Telegram's own update for it
  arrives later and finds it kept. A reaction we set shows at once too; Telegram's update with
  the new counts follows.
- Deleting only from this account's own view sends `revoke: false` (private chats); channels
  and "everyone" delete for all.
- `Tg` fields: `outbox` is per chat the newest of our messages they have read; `warm` says when
  each chat's newest page was last fetched (a failed fetch removes it), and a chat on screen gets
  it again after 10 minutes, by the wall clock so that sleep counts; `password` is
  where `Password` on the bus hands the answer while sign-in asks; `typing` counts per (chat,
  who) so an older "typing" ending does not clear a newer one; `topic` is the forum topic
  shown now (General needs no reply id).
- A notification is titled with the person's name, or the group's, and each line then says who
  (a group's lines start with the sender's first name).

## Chats and messages into the store (`sync.rs`)

- Ids: a chat is its Bot API id as text ("12345" a person, "-12345" a small group, "-100..." a
  channel or supergroup); a message is its number within the chat.
- `is_group` is true for groups, supergroups and channels: shown with sender names; a
  channel's posts are its own and carry no sender.
- A person's name is as Telegram gives it: for a contact, the name you saved. Someone you have
  not saved, or a bot, is a stranger and never counts as their chat.
- Telegram leaves the "outgoing" flag off in Saved Messages, where everything is ours, so a
  chat id equal to our own counts as ours; those messages are read as they are written.
- A reply to a forum topic's first message that quotes nothing is no reply. A reply header to
  another chat gives only its quote.
- A chat's history is paged from the mark it is whole down to (`reach.rs`), never from its oldest
  message held: pins and search matches put years-old messages in the store, and paging from one
  skips all between. Only a page moves the mark. A chat whose newest messages, at start-up or on
  its first page, don't meet those held starts over from its newest, and takes the older mark back once a page reaches it.
  A topic has a mark of its own, for as long as the daemon runs.
- `ListAround` (`around.rs`) asks Telegram for both sides of a message unless the chat is held whole
  that far back, and never moves the mark. A message it finds that hasn't arrived yet is left out:
  kept here first, it would no longer be new when it arrives, and nobody would be told.
- Telegram answers "too long" for a chat that missed too much, and grammers moves past it without
  telling anyone. A channel's or supergroup's messages are numbered one by one, so one that skips a
  number (`last_received`) waits (5 s at most) for the newest page, whose new messages arrive first
  and in order, since the shell puts each at the end. A gap larger than the page is marked, and
  `Missed` has an open chat start over. Only one batch arrives at a time (`arriving`). A message
  deleted before it reached us skips a number too: that costs one page. Private chats and small
  groups share one numbering, so there only the page fetched on opening shows what was missed.
- A message already held is stored again as it is now (views, counts, buttons change). History
  and live messages both carry their reactions; a message naming none has none left.
- An archived chat that isn't muted leaves the archive at its next message and notifies, unless
  the account keeps such chats archived (`keep_archived_unmuted`, or `keep_archived_folders` for
  those a folder names): then only a mention notifies. No update tells those settings changed, so
  they are asked as such a message arrives, at most every `KEEPING_FRESH`.
- "For ever" mute comes as a date far ahead (`i32::MAX - 1` and up) and is stored as -1.
- A chat whose only unread is a notice ("Alice joined Telegram") has 0 unread; live notices
  never count.
- A group you left or were taken out of is read-only. Channel kinds: broadcast is a channel
  (read-only unless you can post), forum, else group.
- `remember_peers` keeps only whole users and channels (not "min" ones, no access hash) in the
  session so they can be addressed.

## Updates (`incoming.rs`)

- Messages older than 10 minutes when they reach us (caught up after being away) are kept, not
  announced. A message that arrives answered from another device clears its notification.
- Telegram repeats "typing" every few seconds while it lasts and says nothing when it ends:
  the shell clears it 6 s after the last one.
- Telegram names reactions without the emoji mark (U+FE0F): its heart is a plain outline, so
  symbols and dingbats (U+2100..U+33FF) get the mark. A custom emoji shows as the heart it
  stands in for; the paid reaction as a star.
- Reactions come as counts (and who, only in small chats): ours is stored under "" and the
  others under stand-in senders (at most 99 per emoji). A "min" update (big channels) does not
  say which is ours: the one held stays ours.
- Outside channels a deleted message's number is the account's own, so the chats holding it
  (all but channels) are all asked.
- An edit without an edit date is Telegram filling something in (a link's preview), not a text
  change.
- A folder changed in another app is fetched again when next asked; pins changed anywhere make
  the shell ask for the pins again.

## Session (`session.rs`)

- grammers' session in our SQLite: it holds the home DC, the keys per DC, the peers we may
  address (id and access hash) and the update sequence. grammers' own SQLite session would
  bring a second SQLite (libsql), so we use the store's rusqlite.
- Everything is also held in memory, because grammers asks for the home DC and DC options on
  every request, synchronously. Every change is written through at once.
- `signed_in` is true once the self user is cached. `wipe` forgets the account; the static DC
  addresses come back by themselves.
- The `peers` table writes ids as the Bot API does (users > 0, groups < 0, channels -100...)
  and a channel's kind as 1 broadcast, 2 megagroup, 3 gigagroup, 4 community.
- Asking for the self peer before its id is known returns the cached self user.

## QR sign-in (`login.rs`)

- As Telegram Desktop does: the phone scans `tg://login?token=...` (Settings, Devices, Link
  Desktop Device) and accepts it; the account may then ask for its two-step password.
- `auth.exportLoginToken` gives a token for about 30 s. When the phone accepts it an
  `updateLoginToken` arrives and the next export answers with the authorization, or with the
  datacenter the account lives in (the token is then imported there). The code is shown for at
  most 5 minutes, redrawn between 5 and 60 s.
- After signing in the user is cached as "self" and the update state stored, as grammers does
  after its own sign-in methods; that is how the session knows it is signed in.
- The password step waits for `Password(text)` on the bus and asks again on a wrong one.

## Usernames (`usernames.rs`)

- "@name" or a link (t.me, telegram.me, telegram.dog, with or without /s/) typed in the search
  starts a chat by public username. Usernames are 4 to 32 letters, digits and underscores,
  starting with a letter; an invite link ("t.me/+...") is not one, and a name typed plainly
  is a search of the chats.
- The bus lists chats synchronously, so `address` blocks on Telegram for up to 3 s the first
  time a name is asked (only on a multi-threaded runtime) and never again: the answer,
  including "no one", is cached for the run. A failure to answer (not connected, too slow) is
  not cached and is asked again.

## Stories (`stories/`)

- A story is a message of the Status chat (STATUS_CHAT, in no chat list), id "<poster>:<story
  number>", so the shell shows, marks seen and deletes it as it does WhatsApp's Status. It is
  gone when Telegram says it expires.
- Seen: Telegram keeps, per poster, the newest story read. Looking at one here reads up to it,
  and the poster finds you among its viewers.
- Muted: the posters Telegram calls hidden, whose stories it lists apart (kept in the store's
  meta as `story_hidden`). Ours go to your contacts, as Telegram's apps post them unless told
  otherwise.
- A listing older than 10 minutes is asked for again when the shell next lists stories; a
  failed listing is retried after 1 minute, not on every ask. Stories held at once are capped
  at 5000, more than anyone's contacts post. A listing leaves some stories out as "skipped";
  they are fetched whole by number.
- Story media is asked for again on fetch: file references run out.

## Media, details, voice

- A message's media is asked for again when fetched: Telegram's file references run out, so a
  kept one goes stale. A chat picture is fetched again after a week (people change theirs). A
  download tells the shell how far it has come at most every 250 ms. A download's `.part`
  file is removed unless it was put in place, also when the fetch is dropped halfway.
- Details asked of Telegram stop being waited for after 15 s. At most 200 members are listed
  (a big group's first), also for mentions. Telegram refuses a change to what is so already
  (`*_NOT_MODIFIED`); that is no failure.
- The full-size picture is fetched on every ask: details are opened rarely and a picture
  changes. A person's own choice of photo for them comes first, as Telegram shows it.
- A channel's date is when you joined it, so it counts as "created" only for its maker. A
  channel shows its members to its admins only. A public group's invite link is its name
  (anyone in it may hand that on); making a new main link stops the old one working. Setting
  no admin rights makes an admin a member again. What Telegram says about a change ("...
  renamed the group") comes back as an update like any message.
- Voice messages are Opus in Ogg with Telegram's bars: 100 levels of 0..=31, 5 bits each from
  the lowest bit of the first byte up. Telegram forgets "recording" after a few seconds, so it
  is said again every 5 s while a recording lasts. Only one recording at a time: an open one
  is dropped for a new one. A sent voice message is kept with its file already.

## Text styles (`format/`)

- Telegram keeps a message's styles as entities beside the plain text, with offsets and
  lengths in UTF-16 code units. The shell reads and draws the marks people type in chat apps:
  `*bold*`, `_italic_`, `~struck~`, `` `code` ``, ```` ```block``` ````. Coming in, entities
  become marks; going out, marks become entities, by the same rules the shell draws them by
  (its markup function), so what you see while typing is what arrives. An offset that cuts an
  emoji in half falls at the emoji's start.
- The mark patterns follow the shell's regexes: `(?<![\w m])m(?=\S)([^m\n]+?)(?<=\S)m(?![\w
  m])`, with `\w` as Python reads it (`is_word`). Code and blocks are cut out first: nothing
  inside them is marked, and marks pair only between pieces of code. Links (http and https
  addresses) are left unmarked. Marks that cross (`*a _b* c_`) are sent as typed. Marks only
  draw where they hug their text and have no letter or same mark right outside; others stay
  plain.
- Underline and spoiler have no mark: they come in as plain text. A text link whose words
  differ from its address is written as the words, then ` (address)`; styles around it end
  before the address and go on after it.
- Writes for one text are ordered by position, then rank (closing marks, an address, opening
  marks), then by size so the inner mark closes first and the outer opens first.
- A mention the shell wrote as `@<chat id>` (5 digits or more, standing alone, as WhatsApp's
  are written) becomes the member's name linked to them; ids that are not a known person stay
  as typed. They are replaced from the end of the text so earlier offsets hold, and the
  entities around each are shifted or grown.
- Telegram's short answer to a send leaves out the entities it took as sent, so they are put
  back into the kept message.

## Folders, topics, pins, search

- A folder is rules (contacts, non-contacts, groups, channels, bots; leave out muted, read,
  archived) plus chats named in or out by hand, some pinned at its top. A pinned chat is in
  the folder whatever the rules say; a folder shared by a link (a chat list) has only the
  chats it names. "All chats" is the whole list already, so it is not a folder here.
- Folder rules are fetched at most once a minute and worked out against the chats the store
  holds, so a folder follows its chats' unread counts and mutes as they change. A folder
  edited in another app is dropped from the cache by `forget`. A folder's own pins replace the
  list's pins in what it shows. `waiting` leaves out muted (unless mentioned) and stranger
  chats, as the unread count does.
- A message belongs to the topic its reply header names (the topic's id is the id of the
  message that opened it); a message with no header is in General (id 1). The service message
  that opened a topic is its first message, so its own id is the topic's.
- Topics are fetched again by id after a page of replies, because that is how the library
  returns whole messages with their senders. While one is chosen (`viewing`), history fetched
  and sends without a reply go to it. Hidden topics and deleted ones are left out of the list;
  General is always first, the rest in Telegram's order (pinned, then latest active).
- Telegram's pins have no length (they stay until unpinned) and a chat may hold many, so they
  are asked of Telegram when shown, not kept apart. Pinning is quiet: Telegram's own line
  ("... pinned a message") comes as an update. Telegram has no starring: a star is kept here
  only.
- The store holds only the pages of each chat read so far, so a search first asks Telegram for
  its matches and keeps them (not as new); the store's own search then finds them among the
  rest. One letter matches nearly everything, so it is not asked. The same search within a
  minute is not asked again, unless it failed. A search on screen does not wait for Telegram longer than five
  seconds; the store's matches show anyway.

## Sharing, buttons, polls, reactors

- A contact can be shared only when its number is visible to this account. A place with a name
  is sent as a venue, without one as a point on the map.
- A link's preview waits for Telegram at most 3 seconds in all (Telegram may still be fetching
  the page; it is asked again after a growing pause). Previews are kept in memory (32) so
  typing past a link does not ask again. The picture is the smallest size at least 160 px on
  its short side, else the blurry one that came along. Where that size exists and didn't come
  in time, the blurry one stands in and neither it nor the preview is kept, so it is tried again.
- Buttons under a message (inline) answer through the bot; a keyboard's buttons send their
  label as a text. A link's button gives its address back; kinds only Telegram's own apps do
  (password, game, payment, mini app, phone/location/poll requests) are refused with a short
  reason. A bot that does its work without a word back ends in BOT_RESPONSE_TIMEOUT, taken as
  an empty answer. A bot changes its buttons by editing: `refresh` keeps the edited message and
  says whether buttons or media changed.
- A vote names options by their text; Telegram knows each by a few bytes the poll gave it.
  "Min" results leave out which option you chose, so those flags stay as kept. Telegram tells
  who voted only as a few faces, not per option, so voters are left empty. A vote's answer may
  leave out where the poll is: it is the poll voted on. A new poll's id is only unlikely to
  repeat (Telegram assigns its own).
- A channel keeps its readers' reactions to itself: nobody is listed. MSG_ID_INVALID (a
  message without reactions or deleted) means what is held is out of date, so reactions are
  asked again. A supergroup's or channel's reactions are not told as they change: the newest
  messages' are asked again each time the chat comes on screen.
