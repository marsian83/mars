# mars-inbox

One messaging app over WhatsApp, Telegram, Slack and Gmail: a small daemon per account, a
shared store and bus interface, and the shell's bar count, peek, Inbox window and call card.

## Accounts and apps

**Account**:
One signed-in login of one app (a WhatsApp number, a Telegram login, a Gmail address, a Slack
workspace). Each runs as its own daemon, so a second account of an app runs beside the first.
_Avoid_: profile, login (the Gmail file holding address and app password), user

**App** (of an account):
The network an account belongs to: WhatsApp, Telegram, Gmail or Slack. It decides what an
account can do (calls, labels, replies, availability) and what its rows look like.
_Avoid_: network, protocol, provider, platform; app alone where mars-shell's App (something
a person launches) could be meant

**Service**:
The code word for an account: its name on the bus and in topics and commands
(`inbox.chats/SERVICE`), such as `WhatsApp` or `WhatsApp2`. In the UI it is an account.
_Avoid_: backend (in the Rust code, Backend is what a daemon implements)

**Daemon**:
The `mars-inbox` process that keeps one account's connection, store and notifications and
answers on the session bus. It works whether or not anything is open.
_Avoid_: bridge (that is the shell core's side of the same bus), client, worker

**Linking**:
Signing a WhatsApp or Telegram account in by scanning a QR code with the phone. Gmail signs in
by address and app password, Slack by choosing a workspace Zen is signed in to.
_Avoid_: pairing (the bus word, `State` "pairing" and `PairingCode`; mars-link's Pairing is another act, a phone with the laptop), connecting

**Workspace**:
A Slack team; one account is one workspace. It is shown by its name and icon wherever an
account is.
_Avoid_: team, org (a Slack Connect chat's other company is `org`)

**Accounts page**:
The window page that lists accounts, their sign-in asks, and what can still be added. Its
rows can be reordered.
_Avoid_: settings, connections

## Views and surfaces

**Peek**:
The small Inbox panel that hangs under the bar icon: the newest chats of every account, and a
conversation opened inside it.
_Avoid_: popup, dropdown, flyout

**Inbox window**:
The full window (panel `messages`): view switcher, chat list, conversation. It opens on All.
_Avoid_: messages app, main window

**View**:
What the chat list shows: For you, All, or one account's own chats. Ctrl+` and Ctrl+1..9 pick
one, in the order the user set.
_Avoid_: tab, filter, inbox (the whole app), feed

**For you**:
The view of chats that wait for the person, in two sections, "Waiting for you" and "Mentions":
unread chats that name or answer them, marked ones, and chats with new replies in a followed
thread. Archived chats never are.
_Avoid_: priority, important, mentions

**All**:
The view mixing the conversations of every account, newest first. It holds conversations only:
an app's own tools (Threads, Activity, Scheduled, Browse channels) stay in its own view.
_Avoid_: unified inbox, everything

**Switcher**:
The line list that picks the view; its account lines can be reordered, and each can be left
out of All.
_Avoid_: sidebar (the whole left column), account picker

**Call card**:
The card under the bar icon for a ringing or running call, with its stage of faces and shared
screen.
_Avoid_: call window, call popup

## Chats

**Chat**:
One conversation in the list: a person, a group, a channel, a mail thread. Every app's own
word (WhatsApp chat, Telegram dialog, Slack conversation, Gmail thread) is a chat here.
_Avoid_: dialog, room, thread (see Thread, Mail thread)

**Thread**:
The open conversation a person reads in the Inbox's pane: its messages, how far back they are
loaded and what is unread. It is never the replies under a message (see Replies); a Gmail chat
is a Mail thread.
_Avoid_: conversation (in code names)

**Unread**:
The number of chats with something new, not of messages. A muted chat still counts when
something in it names or answers you.
_Avoid_: badge count, notifications

**Marked**:
A chat set unread by hand ("Mark as unread").
_Avoid_: flagged, starred (messages are starred)

**Pinned chat**:
A chat held at the top of its list.
_Avoid_: sticky, favourite

**Archived**:
A chat moved out of the main list (a mail thread out of the inbox). It stays reachable under
Archived.
_Avoid_: hidden (hidden from All is something else), done

**Hidden from All**:
An account left out of the All view only; For you and its own view still show it.
_Avoid_: muted (a muted chat is another thing: it stays in All and still counts as Unread), disabled
The filter's label in the UI is "Show in All".

**Draft**:
Words left written in a chat and not sent; the list row says "Draft:". A Gmail draft is also
kept in Gmail, and a chat of kind "mail-draft" is a draft with no thread yet.
_Avoid_: unsent, saved text

**Folder** (of chats):
A named subset of the chat list: Telegram's folders, Slack's sidebar sections, Gmail's
Starred, Sent, Drafts and Important. Gmail's own labels are folders marked `label`.
_Avoid_: tab, category, section (as the user sees them); a folder of files (Files')

**Label**:
A Gmail label put on a mail thread, shown as a folder and as chips in the thread's head.
_Avoid_: tag

**Forum topic**:
One topic of a Telegram forum group, with messages of its own, shown by a bar over the chat.
_Avoid_: thread, channel

**Channel**:
A group conversation with an audience. A Slack channel can be public or private and browsed
and joined; a Telegram channel may not be posted in.
_Avoid_: room, group (a chat of several people with no audience)

## Messages

**Message**:
One item in a chat: text, a file, a poll, a place, a contact, a sticker, a mail, a notice.
Edited or fetched again, it is the same row, changed.
_Avoid_: post (Status posts are a kind), entry

**Notice**:
A line about the chat itself, such as a timer change or a pin, not written by anyone. Not
mars-shell's Notification, which a note posted outside the Inbox is.
_Avoid_: system message, event, notification

**Bubble**:
How one message is drawn: its words as rich text, time, ticks, quote, media and cards.
_Avoid_: card (a card is a link, place, contact or document inside a bubble)

**Quote**:
The line a message shows of the message it answers; a click goes to that message. In mail it
is the quoted history under the body, folded behind "•••".
_Avoid_: reply (that means replies, below), citation

**Album**:
Photos and videos sent one after another with nothing beside them, drawn together in a grid.
_Avoid_: gallery, carousel

**Mention**:
A name in a message that points at a person (or `#channel`, `@here`), shown as "@Alice" and sent
in the app's own form.
_Avoid_: tag, ping

**Star**:
A message kept for later, from the message menu, and found on the Starred page across
accounts. Slack's own Star is Save for later; Telegram's stars are kept here.
_Avoid_: bookmark, favourite

**Pin (a message)**:
A message held at the top of its chat, for a length picked in the menu ("Pin for").
_Avoid_: sticky

**Forward**:
Send a message into another chat, also several at once.
_Avoid_: share, resend

**Sending message**:
Your own message shown at once as `sending-N`, then replaced in place by the daemon's copy. A
failed one stays, marked, and can be sent again.
_Avoid_: pending, optimistic message

## Replies, reactions and polls

**Replies**:
The conversation under one Slack message, shown in its own pane; a message carries a count
and a strip of the people who answered. Following a thread puts its new replies into the
chat's unread and into All.
_Avoid_: thread (in the UI and code, "Thread" already means a whole conversation), comments

**Reaction**:
An emoji put on a message by a person, several allowed per person where the app allows. Shown
as pills with counts.
_Avoid_: emoji (the picture), like

**Reactors**:
The people behind a reaction. Hovering a pill names up to three and counts the rest; a
right-click lists everyone.
_Avoid_: reacters, who liked

**Poll**:
A message with a question and options people vote on. Each option shows a count and, where the
app says, the faces of its newest voters.
_Avoid_: survey, vote (the act is a vote on a poll)

**Voters**:
The people who chose one poll option, newest first, as name and picture. WhatsApp tells them
per option; Telegram only gives a few faces for the whole poll.
_Avoid_: respondents

**Faces**:
A row of overlapping pictures with a count, used by a poll option's voters and the replies
strip (the FaceRow component). Clicking it opens the people list.
_Avoid_: avatar stack, facepile

**People list**:
The card that lists people with their pictures, one per row, with tabs when there is more than
one group (all reactors, or each emoji's); the PeopleCard component. Your own row takes your
reaction or vote back.
_Avoid_: ReactorsCard (its old name), popover

**Sticker**:
A picture message that may move, sent as itself, not as a photo.
_Avoid_: emoji, GIF

**GIF**:
A short silent looping video sent as one, played in its bubble while the conversation moves.
_Avoid_: animation, sticker

## Status and presence

**Status post**:
A picture, video or text post that lasts a day: WhatsApp's Status and Telegram's stories alike.
They are messages of the chat `status@broadcast`, shown in the Status strip, not in any list.
_Avoid_: story (Telegram's word), moment, update

**Status strip**:
The row of faces over the list: yours first, then people with something unseen, the muted last.
Each opens the viewer.
_Avoid_: stories bar, carousel

**Availability**:
Whether a person is active, away, paused or in a huddle, with their emoji and words. Fetched
only for the people on screen.
_Avoid_: presence (the bus signal for online and last seen), online status

**Your status**:
Slack's emoji and words about you, with when it clears. Not a Status post.
_Avoid_: custom status, mood

**Huddle**:
A Slack audio room of a chat; the chat shows "Huddle on" with Join, and it opens in the
browser.
_Avoid_: call (a WhatsApp call rings in the app)

**Call**:
A voice or video call, one to one or a group, answered from the call card. WhatsApp only.
_Avoid_: ring, huddle

## Mail

**Mail thread**:
A Gmail conversation, one chat of kind "mail": its subject is its name and each mail is a
message of kind "mail" with a quote cut off its body.
_Avoid_: email chat, conversation

**App password**:
The Google password for one app that Gmail's account page creates, typed into the Accounts
page with the address.
_Avoid_: password (that is Telegram's two-step password), token
