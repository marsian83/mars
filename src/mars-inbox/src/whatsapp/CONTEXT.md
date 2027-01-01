# whatsapp

## Daemon (`mod.rs`, `daemon.rs`, `connection.rs`, `bot.rs`, `startup.rs`)

- One person has two ids, a phone number and a hidden one (`@lid`). WhatsApp addresses them by
  either; a chat is kept under the hidden one wherever it is known, as live messages do
  (`Wa::canon`, `canon_str` for ids that arrive as text: history, another device's action).
  `fold` merges the chat kept under the other id into it (never for groups).
- `LOOKUP` (3 s): a lookup on the way to a notification (a picture, a group's name) never
  holds it longer.
- The shell repeats which chat is on screen every 20 s; silent for longer than `VIEWING_FOR`
  (50 s), none is. A chat's older messages are asked of the phone at most every 20 s per chat;
  the phone needs a message to start from, so a chat with none asks for nothing. The answer
  comes back as history if the phone is online.
- `Wa.leaving` is set once we mean to go: what happens after (the client stopping, a log-out)
  is not a lost connection. `client` and `bus` are set after the pieces that need `Wa` itself
  exist; `weak_self` lets tasks the daemon starts hold it. `fetches` is keyed "chat/message": a
  second ask for a file joins the first. `previews` holds link previews made lately, by
  address.
- Chats we don't keep: channels, status broadcast, broadcast lists (`kept`).
- Sending: the library keeps no disappearing-messages timer of its own, so `send_in` adds the
  chat's timer; a message sent without it would stay while the others go.
- Signed out (by us or the phone): the session's keys are dead. `forget_session` removes the
  session files so the next start pairs afresh, and the unit is disabled under systemd so
  nothing starts it until someone asks. Only "this device was unlinked" (`LoggedOut`,
  `UnknownLogout`) kills the keys; any other refusal (a paused account, a lock) may pass, so
  the session is kept for it.
- Logout lets the answer to the D-Bus call leave 300 ms before the process exits. The client
  stopping after our own logout is not a failure; the client giving up by itself before anyone
  linked means nobody scanned the code, so the unit is disabled and the process exits with 4.
- A different account than the store was for wipes the store (two people's chats would mix).
  The hidden id is kept as meta `lid` because a mention of you may name you by it. People known
  only by hidden id get their number from the session where it knows it, so they are named as
  WhatsApp names them.
- First time a store meets an account (`synced` meta): groups and the full app state
  (contacts, mutes, archives) are fetched as a fresh pairing would, so an account paired
  before the store existed has names and mutes. If the library dropped events (queue full) the
  sync is not marked done and runs again next start.
- Start-up clears an echo canceller a crash mid-call left loaded. View-once messages stored
  before they were recognised (as photos that could never be fetched) are retitled once
  (`once` meta).
- Bot settings: presence policy is manual, never "online" on our own, because WhatsApp sends a
  device that is online the messages' attention and the phone would stop ringing for them.
  Event delivery has room for a whole burst (hundreds of contacts arrive at once, one event
  each) because the library drops what doesn't fit, names and all. The device props list us as
  Chrome on "Mars" (the connection itself says web browser, so a desktop type contradicted it)
  and ask for a year of every chat, and older messages whenever asked. They are sent only when
  an account is linked: one linked earlier keeps what it was linked with.

## Presence (`presence.rs`)

WhatsApp tells a device about others only while it says it is online itself, and a device that
is online takes the messages' attention away from the phone. So we are online exactly while a
chat is on screen here, never otherwise. `sync` brings what WhatsApp knows of us in line with
what is on screen: online and asking after the chat's person while one is, away otherwise. One
at a time (`presence_turn`), each looking at how things stand when its turn comes, so a quick
there-and-back ends where the shell ended. `LOOK_EVERY` (15 s) is how often `watch` checks the
chat is still on screen. A new connection starts not online, whatever the last one was.

## Sending (`backend.rs`, `send_text.rs`, `actions.rs`, `chats.rs`)

- A reply's quote carries the original as we hold it: the whole kept message for media, the
  text otherwise. The answer is kept as sent so a later edit of it stays an answer. An answer
  to someone's Status is quoted from the Status post and sent to its poster. A private reply
  (`ReplyPrivately`) is quoted from the group the same way; its `quoted_id` stays empty because
  the original isn't in this chat.
- Whom a text names is listed beside it, as WhatsApp marks a mention; a link's preview is
  attached as the phone sends it (it is mostly made while the text was typed).
- A reaction names its message by who sent it wherever that isn't plain from the chat. In a
  group a read receipt names the sender, so one receipt per sender; playing a voice message
  names whose message it was.
- WhatsApp takes a change to a message for 15 minutes after it was sent. Messages that exist
  only here (a call's line, id `call-...`) have nothing to tell WhatsApp. An edit keeps an
  answer an answer (same message, other words) and re-marks whom it names. Deleting for
  everyone: ours, or anyone's where we run the group; otherwise from our devices only.
  Forwarding drops what the message answered and marks it forwarded.
- Each chat setting goes to WhatsApp as a chat setting (the phone and other devices follow it)
  and is kept here as soon as WhatsApp has it. Mute is until a time in seconds, for ever (-1)
  or off (0); it is stored in ms. Archiving also unpins, as on the phone. A chat marked unread
  by hand is unmarked everywhere once it is read here.
- A phone number typed into search starts a chat: 8 to 15 digits; ten digits alone are taken
  as the account's own country's, and only +91 accounts are known.
- An archived chat notifies only for a message that names or answers you, as a muted one does
  and as the phone does; its calls still ring. An account with "Keep chats archived" off
  (`unarchives` meta) has a chat leave the archive at its next message instead. WhatsApp tells
  the setting only at the first full sync and when it changes, so without it chats stay archived.
- A chat's notifications belong to `chat_notes`; only a call's buttons (answer, hang up) are
  answered in `notes.rs`.

## What arrives (`incoming/`)

- A message older than `STALE_AFTER` (2 min) when it reaches us was queued while we were
  away; the phone has already shown it, so it gets no notification and no photo prefetch.
- View-once photos, videos and voice messages are kept from linked devices: only that one
  exists reaches us, shown as kind `once` ("open it on your phone").
- A quote's id is kept only when the quoted message is in this chat (not a Status). The whole
  message is kept (`raw`) for media and for anything that shows more than its line (a place, a
  contact, a poll, a link's preview).
- A photo of an album arrives wrapped as the album's child; it is shown as itself, with the
  album's association moved onto it where the wrapper carries it.
- A message that names you (in a group: or everyone, or answers you) reaches you even in a
  muted chat. One answered from the phone clears whatever we were showing for the chat. A
  small photo is fetched at once so it is there when the chat opens, and the message is
  announced again once it has it. Kind `notice` is a line about the chat: nothing to fetch,
  nobody to tell.
- A delete is followed only from the message's own sender, or as a group's admin.
  The admin's (`AdminRevoke`) is taken from the server's stanza as it is, not checked against
  the group's admins: this relies on the server refusing it from anyone else.
- A notification is titled with the person's name, or the group's with each line saying who.
- A reaction is kept on its message, not as a message; only one to something of ours calls for
  you.
- Mute end as WhatsApp gives it is seconds or ms, 0 or absent for none; ours is ms, -1 for
  ever.
- History: Status posts come as the conversation `status@broadcast` (asked of the phone with
  MoreHistory).
- Receipts: in a group one member's receipt isn't everyone's; a message is read once all
  members have read it. `ReadSelf` is read on the phone or another linked device.
- A contact update names the same person under both ids (number and hidden); while a full sync
  is running (hundreds at once) the lists are reloaded when it is done instead of per contact.
- `StreamReplaced`: two of us on one session can't both stay; the newer has it and we exit
  quietly (status 0). Status mutes from another device are kept under both of the person's
  ids because their posts may carry either.

## Message details (`details.rs`, `mentions.rs`, `polls.rs`, `info.rs`)

- Details are read from the kept message each time a message is shown. A Status post's colour
  and typeface come from its extended text. A link preview shows only where the sender's app
  made one (a title); a bare link is just text, and the big card's picture is the poster
  (fetched once). D-Bus strings can't hold NUL, so they are stripped from title, description
  and url. A place opens in OpenStreetMap at street zoom (17). A contact card gives one person
  per number as "name\tnumber\twhatsapp id" (the id from the `waid=` parameter); vCard lines
  that start with a space continue the one before.
- WhatsApp writes a mention into the text as "@" and the digits of the person's id, and lists
  whom it means beside the text; "@all" in a group is everyone, marked apart
  (`non_jid_mentions`, not anyone's id). The store turns digits back into names as it shows a
  message; `mark` matches them to members as a message goes. In a chat with one person, the
  person is matched by either of their ids' digits. A hidden id's number is learnt in passing
  from group metadata, for the name. Group sizes are cached ten minutes (for whether all
  others have read a message). Member lists put saved names first, then "~ their own" and
  numbers.
- Polls: a vote travels encrypted with the poll's own secret, which comes inside the poll
  message (`message_context_info`); the raw kept message carries that secret, and a poll we
  send is stored with ours added. A voter's latest vote is the one that counts. The poll's
  creator id is what the encryption names: for ours, the id used where the poll was asked (the
  hidden id in a group or a chat kept under hidden ids, else the number), stored under
  `poll-creator:CHAT:ID`; decryption also tries the other id. WhatsApp has several poll
  message versions (v1, v2, v3, v4 wrapped, v5, v6); `creation` reads whichever came. Votes
  are kept under the id history keeps people by, so one person is one voter; our own vote has
  an empty voter. A poll's "any number" of choices is, to the library, as many as there are
  options.
- Chat details: the full-size picture is fetched each time details are opened (rare, and a
  picture changes), as a `.full.jpg` beside the small one. Group members sort admins first,
  then by name, saved names before "~ their own" and bare numbers. A change of disappearing
  messages made here doesn't come back to us as an event, so a notice line is added to the
  chat ourselves. WhatsApp offers a day, a week and 90 days. A lookup that doesn't answer
  within `LOOKUP` fails with "X didn't come".
- WhatsApp keeps up to three pins in a chat, each for a day, a week or a month; 7 days is the
  default when a pin does not say. A star is kept with the account, so the phone follows.
- A shared contact is a vCard as a phone sends one: the name and the number marked as
  WhatsApp's (`waid`).

## Status (`stories.rs`)

- Status posts are messages of the chat `STATUS_CHAT` (in no chat list), so they are fetched,
  shown and deleted like messages; they are cleared a day (`LASTS`) after posting, swept every
  30 minutes.
- A viewed post is marked seen once the poster is told (offline it stays new).
  With our read receipts off nobody is told (then neither side learns who saw what). The
  setting is asked of the server and trusted for 10 minutes; if it can't be read, the last
  answer still counts, and without one the post stays new.
- Our posts go to whom the phone's Status privacy says (all contacts, an allow list or a deny
  list); the audience comes from the account's synced privacy action, and close-friends or
  custom lists can't be posted to from here. A listed person may be listed by either of their
  ids (number or hidden).
- Who saw our post comes back as receipts (MessageInfo). A photo posted by someone is fetched
  at once, as the phone does, so it is there when looked at; our own file posts show from the
  file's own path. Posts the history brings that the phone already read are marked seen.
- The muted list is kept as one meta key (`status_muted`), one id per line, under every id of
  the person (their posts may come under either); changes take turns through one mutex so none
  is lost.

## Calls (`calls/`)

- One call at a time. The call itself (signalling, relay, codecs) is whatsapp-rust's; `calls/`
  holds where the one call stands, feeds it the microphone, speakers and camera (`video/`),
  and tells the shell.
- A group call is placed and answered here too. The library never calls a group call
  "connected" (that word is a two-person call's), so it is on once its relay is ours and
  someone else is in it (`watch`). A group call connects before anyone is in it: its ring goes
  on until then.
- A video call is answered with the camera on, as on a phone. A voice call becomes a video
  call when either side turns a camera on (theirs is taken with ours still off).
- Answering and placing a one-person call use Opus: the MLOW decoder drops a phone's 10 ms
  frames at the start of each sentence and loses its first words. A group call answers per
  member and keeps MLOW.
- An offer older than 45 s when it reaches us has already rung out on the phone: it is
  dropped (the phone has its missed call). Nobody rings longer than a minute; if the caller's
  hang-up never arrives, the ring ends as missed.
- A second caller while a call is on gets "busy" (the offer is rejected), as on the phone.
  Whether a call rings and shows its card is core's to say; we only tell it the chat is muted
  (`Call.silent`).
- A reject with a reason ("busy", "enc") is one of their devices that can't take it (a linked
  one without calls, one already in a call); their other devices ring on. A reject with none
  is a decline. Hanging up while an answer is still on its way ends the call as soon as it is
  through. A terminate before we answered is the caller giving up; after, it is the end
  of the call.
- "Call ended elsewhere" (answered or declined on the phone) closes our ring and leaves no line
  in the chat: nothing was missed. A missed call waits for the user like a message; any other
  end is only history in the chat.
- When the relay refuses us the library ends the call only on our side: `give_up` terminates
  it so their phone does not ring on until it gives up.
- The library keeps a mute chosen while ringing to this side (no device had the call yet):
  once the call is active it is told to them, together with what there is of our video (a
  video call that came on with the camera switched off shows as off to them).
- A call placed or answered as a video call has their camera on with no word of it: their
  first picture arriving is the word. It counts once the call has its handle (the handle can
  come after the picture).
- `Video`'s callback that reports "note" is called from a task, not inline: it may fire while
  the call's lock is held (a video being dropped).
- `tell_ours` runs one at a time (`Calls.telling`). It asks the library what the call holds of
  our video rather than keeping its own record, so a camera that couldn't come on earlier
  leaves nothing wrong behind. If our picture can't be sent, the camera goes off. `to_tell`
  input: `flowing` is our picture flowing; `none_wanted` is no picture to be sent (camera off,
  or switched off with the camera key). A camera still starting is neither. A call whose video
  asks (UpgradeRequest) is answered by taking it (`on_their_video`), so `to_tell` stays silent
  on a pending asking either way.
- Sharing a screen takes the camera's place; the camera comes back when sharing stops if it
  was on before, else our video goes off. Putting the picker away changes nothing.
- `watch` ticks every 400 ms. A call just placed may not have a phase yet: "no phase" only
  means over once it had one. Group media stats are logged about every 5 s (12 ticks).
- Group roster: a call that began between two people is named after everyone in it from then
  on (`names_of`: "Alice & Bo", "Alice, Bo & Dev", "Alice, Bo & 2 others"). Our own ids (lid
  and phone number) are how the roster names us.

## Call video (`video/`)

- The camera goes through GStreamer (`gst-launch-1.0`, a subprocess) into H.264 that the call
  carries as it is. Theirs arrives as access units. Both go to the shell through two named
  pipes it plays (in the account's runtime folder); the shell decodes and draws, nothing is
  decoded here.
- Camera source: the camera selected in Settings, through mars-camera's link to its device
  (`/run/mars-camera/selected`; PipeWire's node for it offers a format the loopback then
  refuses, -22). Selecting another one mid-call moves the call to it. Without the link,
  PipeWire's default camera. `MARS_INBOX_CAMERA` names another GStreamer source instead
  (`videotestsrc is-live=true` to try without one).
- The camera key's switch is `/run/mars-camera/switched-off`, which mars-camera keeps there
  while the camera is switched off, giving every app black meanwhile.
- Asked for while the key has it off, the camera waits for the key and the call goes on
  without our picture. Switched off mid-call, our picture stops at once and comes back with
  the key. `follow` looks at the key every second while the camera is wanted and restarts a
  pipeline that ended, backing off 1 s doubling to 10 s while it keeps ending before a
  picture.
- A shared screen takes the camera's place (a call between two has no second picture; sharing
  is sending the screen as our video) at 1280x720, 1.5 Mbit/s, so text can be read on a phone;
  the camera is 960x540, 0.9 Mbit/s. 15 fps, a keyframe every 3 s.
- A camera that gives no picture for 5 s is reported "silent" (a driver that didn't start): the
  call goes on, saying so. A still screen may give none and is fine. Notes to the call: ""
  nothing wrong, "off" (camera key), "silent", and "share-ended" (the shared stream ended: its
  window closed or the portal stopped it).
- Pipes: a pipe is written from a thread of its own, so a slow reader drops frames and never
  holds the call up (6 queued). A reader that opens late, or after a frame was dropped, is
  given nothing until the next keyframe, so its decoder never starts mid-picture; when a
  reader appears we ask them for a keyframe now (the frames after the last one we have need
  the ones in between, which it never had). A write into a full pipe is retried up to 150 ms.
  With no reader, opening gives ENXIO and the frame goes nowhere.
- In a group call each person's picture gets a pipe of their own (one decoder can't take two
  people's pictures), at most 4, in the order they first came; one that gave no picture for 10 s
  (left, camera off) loses the place, and a pipe's number is never used again. `OnGroup` reports
  (their id, pipe path, quarter turns).
- A full queue to the call drops that frame. Each pipeline has a generation number; the newest
  one counts, an older one's end says nothing about it.
- A Sending's gst process is killed when it is dropped (`kill_on_drop`, and `Drop` calls
  `start_kill` too so the test can read the field).
- `Video::close`: the library may hold on to its ends of the channels a while after the call
  is over, so close lets go of both pipes and the channels.

## Streaming check (`stream.rs`)

- WhatsApp checks a file whole: a MAC over all of it, at its end. A video or voice message may
  also carry a "streaming sidecar": a 10-byte HMAC for every 64 KiB window of its encrypted
  form, each window starting with the 16 bytes before it (the first with the starting block,
  the IV), so it carries the cipher's chaining. Worked out against WhatsApp's own videos on
  2026-11-13: whatsapp-rust's uploads put the 16 bytes after the window instead, which
  WhatsApp's don't match.
- whatsapp-rust hands us the file decrypted as it comes. Encrypting it again gives the bytes
  WhatsApp encrypted (the key and the starting block are the message's), so each window is
  checked against the sidecar as soon as it is here. What the shell is told it may play
  (`checked`) is only ever what has passed. A window that doesn't match stops the fetch. The
  end, past the last whole window, is checked by the whole-file MAC whatsapp-rust checks
  anyway.
- Window `i` is the encrypted bytes [i*64K - 16, (i+1)*64K): once checked, the file is good up
  to (i+1)*64K. The file on disk has the bytes before `checked` is raised (flushed first): the
  shell reads it from there. A seek (a retry) starts the checking over.

## Media (`media/`, `voice.rs`)

- Everything here is a cache: a picture, thumb, poster or fetched file can be lost and fetched
  again, so `dress` clears a `media` path whose file is gone.
- A profile picture is fetched once and kept a week. An empty file means "has no picture, or
  we may not see it" and is remembered for the same week.
- A video's preview that comes with the message is a blur, so a fetched video also gets a
  sharp first-frame poster (`.poster.jpg`) beside its file. A sent video keeps its file where
  it was (often the user's own folder) and gets its poster in the cache. A photo's preview is
  kept only until its file is here; a video keeps its preview as its poster.
- Limits: nothing over 200 MB is fetched (a long video belongs on the phone); a photo, sticker
  or GIF of 3 MB or less is fetched as it arrives; nothing over 64 MB is sent (the file is
  held in memory while it goes).
- A fetch is decrypted as it comes, straight to `NAME.EXT.part`, never held whole in memory,
  then renamed: the file is there whole or not at all (a half file would show as a broken
  picture). The message is announced again once it is.
- Progress is told a few times a second at most and only per percent more; what may be played
  (Checked) is told at once for the first window, then ten times a second at most.
- `stream` returns at once with where the file grows; if the fetch ended before it began, the
  file was there already or it could not start.
- A fetch under way is a `Flight`, keyed `chat/id`. A fetch started for a stream runs in a
  task of its own (cancelled by `cancel`); one asked for through Media stops when that ask is
  dropped, and `Network`'s Drop then tells whoever waits ("stopped").
- WhatsApp keeps media a few weeks. When a download is refused, or no longer is the file the
  message describes, the sender's phone can be asked to upload it again (`Ask`): Unasked
  (fetched on arrival) never asks; Shown (photo or sticker of the open chat) asks once per
  message, kept in the store so a restart does not ask again; Opened (a tap) asks whenever
  needed. A miss that is not the server's (offline) does not use up the one ask.
- After a new copy is found, the message's stored raw is updated with the new direct path, and
  its old full `url` is cleared, because a downloader would try the old address first. The
  path is set wherever the media sits in its wrappers (sent from another device of ours,
  disappearing chat, view-once, document with caption, edited), as `get_base_message` finds
  it.
- A GIF or a WebP is sent as a document: as a photo the phone would show a still, or nothing.
- whatsapp-rust builds a streaming sidecar with its windows laid out unlike WhatsApp's own
  (see Streaming check). One that does not check out could stop the other side playing the
  video, so a sent video or voice message has none and is fetched whole first, as many are.
- A photo or video's size and turn come from ffprobe (a rotation of 90 or 270 swaps width and
  height); its preview is a 100 px JPEG from ffmpeg, as WhatsApp's are.
- One voice recording at a time: a recording still open is dropped for the new one. A voice
  message goes as Opus in Ogg with 64 bars.

## Link previews (`links.rs`)

- Made the way a phone makes one before sending: og: tags, else `<title>`; the small picture
  (about 100 px) goes inside the message and a larger one (about 600 px) is uploaded beside it
  for the big card. Made once per address and kept 30 minutes (None kept too when the page had
  none), so the Inbox can show it while you type and the send then has it at once.
- Only the start of a page is read (512 KiB): the head is near the start, and a limit on the
  whole body would refuse a long page outright. A page's picture can be a large PNG, so 10 MiB.
  Page, redirects and picture are never fetched from inside our own network (`public_agent.rs`).
- Text has no NULs: D-Bus strings cannot hold them.
- A received preview's large picture is fetched once per file (the second map in `Previews`
  holds those being fetched); a failed one may be tried again later, and the message is told
  again once it is a file.
