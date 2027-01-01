# slack

One account is one workspace, signed in with the session Zen already holds: its `d` cookie
and the web client's token. A channel, DM or group DM is a chat; a reply is a message with a
`parent`. Threads (the replies you follow) and Activity (mentions of you, replies and
reactions to yours) are chats of their own, pinned first.

## Daemon (`mod.rs`, `sl.rs`, `workspace.rs`, `opened.rs`, `dress.rs`)

- Slack's web API is spoken as the browser does, carefully: one limiter for everything, pages
  capped, people fetched as they're needed, and web-client methods given up on for the run
  when a workspace refuses them.
- A session Slack ends stops all traffic. Zen is read again once; otherwise the shell asks
  which workspace (State "sign-in"). A session Zen gave again is not taken again if it dies
  within 10 minutes (`REVIVED_FOR`). While a workspace is being chosen, Zen is read again at
  most every 10 s (`LOOK_AGAIN`).
- Logging out only forgets the session here: it is the browser's, so it is never signed out.
  The sign-out notice is critical and stays until dismissed.
- `Store::quiet_groups` at start-up: channels count only what is for you; DMs, group DMs and
  Threads count everything.
- The shell repeats Viewing while a chat is on screen; 50 s after the last one it no longer
  is (`VIEWING_FOR`). Typing is told to Slack at most every 3 s per chat. The scheduled
  messages are read again on screen at most every 30 s.
- `Sl` fields: `marks` holds per chat (how far it was read, its newest message) in Slack's
  times; `dm_people` is each DM's person, `group_dms` each group DM's (people, Slack's name);
  `members` (who may be mentioned) is kept a little while; `warm` is the chats whose newest
  page was fetched this run; `outbox` carries frames to the socket while it is up; `choosing`
  is where ChooseWorkspace hands the chosen session; `at_laptop` is the compositor saying you
  are using the laptop; `shared_with` is each Slack Connect channel's other workspace;
  `scheduled_wake` says which wait for the soonest scheduled message is the latest,
  `scheduled_read` when they were last read; `prefs_text` is the two notification settings as
  Slack last gave them, `prefs` parsed from them.
- Opening a chat with nothing held of it, or older than Slack's newest, fetches its newest
  page (30 messages); "more history" fetches 50 older ones.
- A workspace emoji's picture is fetched in the background the first time it is asked for
  (`Asked`, as for people's and links' pictures); the lists are reloaded once for a batch of them, a second
  after the first arrives (`emoji_reload`).
- Dressing a message: the Activity row shows where the thing happened (`origin`) and what
  (`activity`); a reaction's row has its emoji as the whole of `reactions`. In the scheduled
  chat the message's `parent` and origin are read from the stored JSON's `_parent` and
  `_origin`. Slack has no quoting: answering a message answers among its replies.
- A sender without a known name is shown with a leading "~" and a narrow no-break space; that
  mark is trimmed when the workspace's name for the person is not known either.

## Session (`session.rs`, `snappy.rs`)

- Zen's profile is the one its `[Install...]` section names, else the profile marked
  `Default=1`, else the only one. Zen's Firefox version, for the user agent, is read from
  `/opt/zen-browser-bin/application.ini`.
- The `d` cookie and tokens come from copies of Zen's `cookies.sqlite` and the Slack local
  storage database, copied with their WAL (the browser keeps writing the originals, and its
  WAL holds what is not in the main file yet). The copies are opened read-write so SQLite
  takes in the WAL, and removed however reading ends (`Copies` drops them). No browser runs.
- The `d` cookie is read as stored (percent-encoded), outside container tabs
  (`originAttributes = ''`), latest access first.
- The web client's `localConfig_v2` is JSON in local storage: raw Snappy when
  `compression_type` is 1, UTF-8 when `conversion_type` is 1, else UTF-16. An enterprise's
  own entry (id starting `E`) is not a workspace. A workspace's icon is a string or the
  largest of Slack's sizes.
- A token that no longer works is fetched again from the workspace's page (`ssb/redirect`,
  `"api_token":"xoxc-..."`) once; None when the cookie is not signed in at all.
- `session.json` is mode 0600, written whole or not at all (a `.part` file renamed). Zen is
  read again only when Slack ends the session.
- `snappy`: raw (unframed) Snappy, as Firefox stores a large localStorage value; only reading.
  The stream is the uncompressed length as a varint, then literals or copies; a copy may
  overlap what it writes (a run). The length limit (64 MB) is far above Firefox's 5 MB quota
  per site.

## Web API (`api/`)

- Requests are the web client's own: `POST https://<workspace>/api/<method>`, form-encoded
  with the page's token, and the `d` cookie exactly as Zen keeps it (percent-encoded, never
  `d-s`), under the Firefox user agent of the installed Zen (read from its application.ini
  `[Gecko]` Min/MaxVersion; 144 when not found).
- Every request waits for the account's one limiter: about one per 400 ms with bursts of
  four; history and replies one per 1.2 s together; Slack's slower methods
  (conversations.list/members, users.conversations, emoji.list, users.channelSections.list,
  subscriptions.thread.getView, client.userBoot, client.counts, dnd.teamInfo) one per 3 s
  each; nothing at all while Slack said to wait.
- A 429 (or Slack's `ratelimited`) is waited out as told (clamped to 1..600 s, 30 s when no
  Retry-After), at most 3 tries per call.
- A dead session (`invalid_auth`, `not_authed`, `token_revoked`, `account_inactive`) stops all
  traffic at once and notifies `died`.
- Web-client-only methods (`client.*`, `subscriptions.thread.*`, `saved.*`,
  `users.channelSections.list`, `blocks.actions`, and the old socket's `rtm.connect`, which
  session tokens may not get) are optional: when Slack refuses one for this workspace or token
  (`team_is_restricted`, `not_allowed_token_type`, `unknown_method`,
  `enterprise_is_restricted`) it is not asked again this run. The same code on an ordinary
  method is only a refusal.
- The edge cache (`edgeapi.slack.com/cache/<team>/...`) is only a quicker way: any answer
  other than a dead session turns it off for the run, and callers fall back to the plain API.
- Answers over 64 MB aren't read (a large workspace's userBoot is a few MB).
- Downloads come from files.slack.com only, uploads go to `*.slack.com` only; neither has a
  limit on the whole transfer, only per step. A cancelled download leaves no half file. Public
  pictures (icons, avatars, custom emoji) are fetched without the cookie, without redirects,
  and never from inside our own network (`public_agent.rs`).

## Live socket (`socket.rs`, `events/`)

- The address comes from `client.getWebSocketURL`, else `rtm.connect`, else Slack's primary
  gateway, with the web client's parameters, Origin `app.slack.com` and the `d` cookie. The
  `START_ARGS` are what the web client sends; they were copied from another open-source Slack
  client.
- Ping every 30 s; nothing heard for 2 minutes is a dead connection. Slack's `reconnect_url`
  is used for the next connect; `goodbye` and errors reconnect after 2 s, doubling to 5
  minutes. Error code 1 means the address for reconnecting ran out; an error naming
  `invalid_auth`, `not_authed`, `token_revoked` or `account_inactive` ends the session.
- A reconnect that was not quick (Slack's `fast_reconnect`, or more than a minute down) catches
  up on what moved. After `hello`, `presence_sub` names whom the shell watches (nobody until it
  does).
- An event type not handled and not in `PASSED` is logged once (debug). `PASSED` holds types
  seen and deliberately not acted on (noise, and what later work will read).
- `message_changed` covers an edit, a replies count, an unfurl, and a delete that left
  replies. `star_added/removed` is the old way of saving a message for later.
- A reply naming you in replies you didn't follow: Slack follows them for you, so they count
  from this one on (`follow_for_mention`).
- Activity row line id: the message's; a reaction's is the message's, then "~who~emoji".
- Read marks from elsewhere: Slack's own unread count decides; without one, whether we hold
  anything newer than the mark.
- Typing is shown only for the chat on screen, or the replies on screen; the shell shows it
  the same way in the chat and in its replies. It clears itself after 6 seconds unless Slack
  says so again.

## Workspace into the store (`sync/`)

- First connect: `client.userBoot`, else `users.conversations` (at most 5 pages, used when
  userBoot is not open to the workspace), then `client.counts`, `users.channelSections.list`,
  `emoji.list`.
- After a reconnect that wasn't quick, only what moved: `client.counts`, then each chat whose
  newest message is newer than the one held, at most 20 of them. The other chats are dropped
  from the warm set and fetched when opened (their newest isn't held).
- At first connect the newest page of the 15 chats with something unread (newest first) is
  fetched; the rest are fetched as they're opened. A catch-up reads at most 4 pages of what a
  chat got since the newest held, so no gap is left where it can be helped.
- Slack's time is a string like "1700000000.000100": `seconds` is the part before the dot,
  `ts_key` orders by (seconds, microseconds), `just_before` is one microsecond earlier (marks
  the message at `ts` unread).
- Threads, Activity and Scheduled are chats listed elsewhere, pinned first in that order.
  Scheduled is listed only while something is scheduled (its time is the soonest's, else 0).
  Activity is kept 30 days.
- Notice subtypes (joins, topics, pins, ...) are lines in the chat and never unread. A file
  message is labelled by its first file's title or name, else its kind ("" for a message that
  is not a file).
- `trim` keeps what is shown and what fetches a message's files; a file's many thumbnail
  sizes, an unfurl's extras and the like are left out. At most 5 attachments are kept.
- A message that is already held has its kept JSON replaced (its reactions, its replies'
  count). A message's replies come from the message itself; followed ones are read up to
  `last_read`.
- Archived and left chats are dropped as they're seen (and as Slack says so live); a chat the
  list doesn't mention stays, since a workspace's list may hold only some.
- A group DM is named by its people's first names (you left out), else by the handles in
  Slack's own name for it ("mpdm-alice--frank--you-1").
- Sections come in Slack's order, which is a linked list through `next_channel_section_id`. A
  section's `type` is "standard" (yours), "channels", "direct_messages", "stars",
  "recent_apps", "slack_connect". Folders: Starred first when it holds any, and "Channels" /
  "Direct messages" when Slack gave none; chats no section names fall into those two.

## Notifications (`notes.rs`)

- DMs and group DMs always count and notify; a channel only for a mention of you, @here or
  @channel (unless the channel silences them), one of your groups or a keyword, unless set to
  everything; nothing from a muted one. Other channel messages make it unread without a count
  (the store's quiet groups). Followed replies count on the Threads row and notify. A
  notification's Reply answers where the message was: in the chat or among the replies.
- Prefs come from `all_notifications_prefs` (a JSON string, as Slack keeps it) and the older
  `muted_channels` list. `suppress_at_channel` means @here and @channel don't count there.
- A reply's notification is keyed "CHAT/PARENT" ("C1/1700000000.000100"); a DM's or group
  DM's count comes from being one.

## People, availability, you

- People are fetched as needed (never the whole list): up to 100 per call from the edge cache,
  else `users.info`; kept in `people.json` and the store; trusted for 6 hours, or until Slack
  says they changed. Pictures are 72 px, fetched once each, four at a time,
  into a file named after the person and the picture's address.
- Edge-cache users carry no image fields, only the picture's hash, which names it on Slack's
  avatar host (`ca.slack-edge.com/<team>-<id>-<hash>-72`), a default picture too, which avoids
  the redirect its gravatar address answers with. A Slack Connect guest's own workspace is
  taken from their profile `team`.
- People kept without a picture are asked about again once after loading. An event's user
  object may carry only part of a user: `merged` keeps what it leaves out.
- Presence, pauses, huddles and custom statuses are asked of Slack only while something of
  them is on screen. `presence_sub` names exactly the people watched and you, only while Watch
  names anyone; it is sent again on each connection and with no one once nothing is watched.
  It is worked out and sent under one lock, so a Watch and a new connection at once can't
  leave an old list standing. At most 500 are subscribed, you always among them.
- Pauses are asked with `dnd.teamInfo` for the newly watched (at most 100 a call, again after
  half an hour at the soonest, a pause of 5 minutes after a failure that wasn't a refusal);
  `dnd_updated_user` says what changes. A refusal (`not_allowed`, `missing_scope`,
  `unknown_method`, `method_deprecated`, restricted codes) stops asking for the run. Some
  workspaces want `team_id` named: a `missing_argument` answer switches that on.
- Custom statuses and huddles come with the people themselves (`users.info`, `user_change`,
  `user_status_changed`, `user_huddle_changed`). A status, pause or huddle that runs out is
  cleared when its time comes, without asking.
- The shell hears of a change only while it watches anyone, and only of the people watched
  and you. Someone no longer watched is forgotten. Until Slack has answered
  `users.getPresence`, you aren't told active (no tickle); it is asked again on the next
  connection.
- You: `users.getPresence`, then `manual_presence_change` and the presence Slack sends while
  anything is watched; your pause from `dnd.info` (or userBoot), then `dnd_updated`; your
  custom status from your own profile, then `user_change`. Set from the shell:
  `users.setPresence` (`away`, or `auto` to be active whenever you use the laptop),
  `dnd.setSnooze` / `dnd.endSnooze` (`dnd.endDnd` for a scheduled pause), `users.profile.set`.
  The statuses offered are Slack's own five, then the last five set here (`statuses.json`,
  newest first, none twice).
- `activity.rs`: you look active on Slack only while you use the laptop. ext-idle-notify-v1,
  on the Wayland display the session gives the unit, says when nothing was touched for 5
  minutes and when you're back (its input form where the compositor has it, so a video keeping
  the screen awake isn't you). The protocol says nothing about the moment it starts, so you
  count as here only once input is seen: a second notification of a second's idleness,
  dropped at its first `resumed`. Nothing goes while Slack hasn't said whether you set
  yourself away. While you're at the laptop and not away by hand, a `tickle` goes over the
  socket at once on coming back and every 4 minutes; while idle nothing goes, and Slack's own
  idle rule turns you away. Without a Wayland display, or without the protocol, nothing is
  ever sent. `users.setPresence auto` is never sent on its own (it would undo an away set on
  the phone).

## Text (`text/`, `rich.rs`)

- A message is read from its `blocks` (rich_text) when it has them, else from its `text`
  (mrkdwn). Blocks that are only an app's layout blocks count as none, and so does rich text
  that reads empty: the mrkdwn is read instead.
- Bold, italic, strike and code are the same characters both ways (`*`, `_`, `~`, `` ` ``).
  What differs is Slack's `<...>` (people, channels, @here, links, dates) and `:name:` emoji.
  People, channels and @here read as "@Alice", "#general", "@here" (set apart by `mentions` /
  `mention_ids`, ids "U...", "C...", "!here", "S..."); links read as their words (named ones
  listed in `links`); a date (`<!date^...|fallback>`) and the like read as their fallback
  words.
- A workspace's own emoji stay `:name:` and are listed in `emoji`; standard ones read as the
  character. `Names::custom` is "a workspace emoji by that name, not a standard one".
- Rich text gives only ids for user groups and channels: the names Slack wrote beside the ids
  in the plain `text` (`<!subteam^S1|@eng>`, `<#C1|general>`) are collected as labels and used
  for them.
- What is sent (`write`): `&`, `<`, `>` escaped; "@U...", "@!here", "@S..." and "@here",
  "@channel", "@everyone" become Slack's mentions, "@all" becomes "@channel"; "#C..." and
  "#name" of the workspace's channels become links. Only at the start of a word, never in
  code, which is left as typed.
- A rich-text quote is read into a scratch `Read` first, so its lines get "> " while its
  mentions, links and emoji still join the message's.
- `rich` is used where a method takes only blocks (a scheduled message is a draft, and drafts
  are blocks): the mrkdwn `write` makes becomes one `rich_text` block. Lines go into sections,
  "> " (as `&gt; `) lines into quotes, "- " or bullet lines into a bulleted list, ``` into
  preformatted; inside a line the marks, people, channels, @here, groups, links and `:emoji:`
  become their elements.
- `shortcodes.tsv` is made from iamcal/emoji-data by `shortcodes.py` beside it. The first name
  of each emoji is the one it is sent to Slack as. The shell's picker may leave out the
  variation selector U+FE0F, so lookups try both. A workspace's own emoji stay ":name:" with
  their picture, fetched into the cache once; aliases are followed at most five deep.

## Replies, scheduled, channels, files

- Slack calls replies a thread: fetched whole when opened (`conversations.replies`, a few
  pages at most), answered with `thread_ts` (`reply_broadcast` sends it to the chat too),
  followed or not with `subscriptions.thread.add`/`remove`, read with
  `subscriptions.thread.mark`. The followed ones are the Threads row
  (`subscriptions.thread.getView`). Slack follows a message's replies for whoever answers
  among them, so sending in a thread marks it followed here too. A message's replies are not
  fetched again within 30 seconds; the followed ones are read at start, the newest page or
  two.
- Reactions: one person may answer a message with several emoji, so reactions stay in the
  message's own JSON as Slack sends them (name, users, count), not the store's one-per-person
  table. Sent by name (`reactions.add`/`remove`); a workspace's own emoji read as ":name:", as
  does any with no character. An empty emoji takes all of yours back. The line shows the
  most-used first; ties keep the order they were first added, as Slack shows them.
- Scheduled: a session's token may not use `chat.scheduleMessage`; the web client schedules a
  draft instead (`drafts.create` with `date_scheduled` and `is_from_composer`) and Slack sends
  it then. So the drafts with a time are listed (`drafts.list`), made, moved and rewritten
  (`drafts.update`), dropped (`drafts.delete`), and sent at once by dropping the draft and
  posting its blocks. One with files (scheduled in Slack's own app) isn't sent at once, since
  `chat.postMessage` can't carry them. A row's id is the draft's ("Dr..."), its time is when
  it goes, its text is the draft's blocks as they read. Its kept JSON has `_origin` (the
  chat), `_parent` (the replies it goes among) and `_draft` (what `drafts.update` needs back).
- `drafts.delete` wants `last_updated_ts` with seven decimals. `drafts.update` refuses the
  extra people Slack adds to a DM's destinations, so only `channel_id`, `thread_ts` and
  `broadcast` are sent back. After the soonest goes, the list is read again 10 s later (it
  went, or failed). A draft due within 5 s is left for Slack to send, not sent now as well. One
  that couldn't be sent now goes back on the schedule at least 60 s later.
- Mentionable people come from `conversations.members` (up to 1000), named from the people
  kept, with @here, @channel and the workspace's user groups first in a channel. They are
  kept 10 minutes per chat (the composer asks each time "@" is typed); user groups 15
  minutes, and 1 minute again when Slack didn't give them. Browse reads public channels one
  page per ask (`conversations.list`); a browsed page is kept 5 minutes and a later ask
  within it reads on from it, unless you joined or left a channel since. 80 is Slack's
  longest channel name. Details show at most 100 members.
- Files are sent the way Slack's current uploads go: `files.getUploadURLExternal`, the bytes
  posted to the address it gives, `files.completeUploadExternal` sharing it into the chat or
  the replies. Fetched from files.slack.com into the cache when opened, with Progress every
  256 KiB and at the end. Files over 1 GB aren't sent (Slack's own limit). A message's first
  file is the first not deleted (`tombstone`) or hidden by the plan's limits
  (`hidden_by_limit`). Files are kept at `media/<chat>/<ts>-<name>`.
- Clips are recorded from the microphone (`crate::voice`) and sent as Slack's own client does:
  the recording remuxed to WebM, named `audio_message.m4a`, with subtype `slack_audio` (Slack
  makes it an m4a and draws it as a clip), then shared into the chat or among the replies.
  `Recorded` is (the recording, its parent, also to the chat).
- Pins never run out; `PINNED_UNTIL` stands for "no end". Save for later is the shell's Star:
  `saved.add`/`saved.delete`, or the older `stars.*` where `saved` isn't open to the
  workspace. What was saved is marked on messages held at start (`saved.list`, 100 asked).
- Search: Slack's own search (`search.messages`, the 20 newest matches) is brought into the
  store before the store is searched, so what was said long ago is found too. The account
  view's find lists the chats those matches are in, then chats whose name holds the query.
- Unfurls: Slack unfurls a link into the message's `attachments`; the first one fills the
  same fields a link preview has elsewhere (`url`, `title`, `description`, `thumb`). A message
  unfurl (a link to another Slack message) is titled with its author. The picture is fetched
  once into the cache, in the background, and the message comes again once it's there.
- Slack Connect: people and channels of other companies are marked with the company's name. A
  workspace's name comes from `team.info`, asked once per workspace and kept in the store;
  until it answers the mark is left off, and lists are reloaded once it is here. `Names` maps
  id to name, "" while being asked; one Slack did not name is asked again after 15 minutes.
- Huddles: which chats have one going comes from the socket's `sh_room_join`, `sh_room_leave`
  and `sh_room_update` and from `huddle_thread` messages (whose `room` says who is there and
  whether it ended). A room is on while someone is in it and it has not ended. A
  `huddle_thread` older than 12 hours is only believed when it says the huddle ended (its end
  may have been missed). Joining is the web client's: the shell opens the huddle's address.
