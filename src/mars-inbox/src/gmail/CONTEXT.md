# gmail

One account over IMAP (reading, and changes as they happen) and SMTP (answers), signed in
with an app password. A thread is a chat, a mail a message.

## Daemon (`mod.rs`, `gm.rs`, `daemon.rs`, `watch.rs`)

- Two connections: the watching one waits in IDLE on All Mail and wakes the working one,
  which asks what changed since it last looked (CONDSTORE) and does whatever the shell asks.
- Gmail ends an IDLE after 29 minutes and a quiet connection can die sooner, so IDLE restarts
  every 10 minutes (`IDLE_FOR`). After a refused login the watcher retries only once someone
  signed in again (Google holds repeated failed logins against you).
- `Gm.work` is the working connection: none until signed in or after it broke. A connection
  that broke during a job is let go; the next job opens a fresh one. Each exchange in a job
  is bounded by `imap::LONGEST`. A kept connection idle past `QUIET_FOR` (1 minute) gets a
  NOOP before reuse; one that doesn't answer is replaced.
- The shell repeats Viewing while a chat is on screen; after `VIEWING_FOR` (50 s) it no
  longer counts as on screen (no notification is shown for it).
- `Gm` fields: `inbox` (`sync::Tail`) maps the newest inbox mails (by UID) to their thread, as
  of the last look. `wanted`, `looked`, `want` are threads opened that the store holds only a part of
  (see `find::want`), the ones already asked for this run, and the wake for the working
  connection. `fresh` is the kept mails of a thread seen read as now and whole, so a look
  doesn't parse them again. `arrived_after` is All Mail's newest UID before this look: only a
  mail above it arrived just now. `drafts` is the account's draft count as last counted.
  `labels_listed` is when the labels were last listed. `signing_in` is what `SignIn` tells
  once a login worked. `signed_in` wakes the watcher after a refused login. `changed` means
  the watcher saw a change.
- Sign-in: `wait_for_sign_in` asks for address and app password until one works (`hint` is
  the address last used); by its end `SignIn` has kept the login and opened the working
  connection. `signed_in_as` makes the store and bus follow whoever is signed in: another
  account's mail is let go. `refused` is Google no longer taking the saved password.
- `Gm::connect` asks for another login while Google refuses the one there is, and tries again
  after `RETRY_AFTER` while Gmail can't be reached.
- The login (address and app password) is kept in the account's state folder, mode 0600. An
  app password is shown in groups of four and works without the spaces.

## IMAP (`imap/`)

- Gmail's own extensions do the work: X-GM-THRID (the thread a mail is in), X-GM-LABELS
  (\Inbox while it's in the inbox), X-GM-RAW (a search written as in Gmail's search box,
  "category:primary"). async-imap parses X-GM-THRID but has no accessor, so `fetch` reads the
  responses itself. Gmail also tells of changes made elsewhere unasked, as a FETCH without
  the thread every fetch here asks for: those rows are dropped.
- `LONGEST` (1 minute) is the longest one exchange may take (a command, or one answer of a
  fetch): past it the connection is taken for dead (a laptop woken from sleep keeps a socket
  nothing answers on). A whole job may take far longer: the first look is hundreds of
  exchanges.
- Fetch item lists: OUTLINE places a mail without its body, WHOLE adds the whole mail,
  THREADS is which threads a change touched (each row with its MODSEQ), CHANGES adds whether
  it is a draft, SHALLOW is the first PARTIAL (64 KiB) bytes, as a search brings a mail in:
  its text, mostly; whole once its thread is opened.
- Drafts: \Draft is a flag in Drafts and a label in All Mail, so `DRAFTS` searches both.
- Only some NOs to LOGIN mean the login itself is wrong (IMAP off, app password required,
  AUTHENTICATIONFAILED) and become `Refused`; the rest ("Temporary System Error", too many
  connections, "log in via your web browser") are tried again.
- `broken` = the connection can't be used any more, as opposed to Gmail saying no to one
  command. `back_to_all` failing counts as broken. `in_folder` always reopens All Mail.
- `Folders`: the folders Gmail names in the account's language, found by what they are for;
  `labels` are the account's own as read (not as IMAP spells them), "Work/Clients" when
  nested, sorted. `validity` and `modseq` are where All Mail stood when it was opened.
- Gmail sends system labels quoted ("\\Inbox") and the parser leaves the escapes in:
  `unquoted`.
- Label names go through modified UTF-7 (RFC 3501 5.1.3); its base64 uses "," for "/" and has
  no padding. `noop` has the server tell what changed in the open folder. `expunge` is
  UIDPLUS's UID EXPUNGE, so only the given mails go.

## Sync (`sync/`)

- Brings the account into the store a thread at a time: the newest inbox threads the first
  time, then whatever changed since the last look (CONDSTORE's MODSEQ), wherever it changed (a
  reply sent from the phone, a thread read on the web). Gmail has no QRESYNC, so a mail
  deleted elsewhere never shows as a change: what left the inbox is found by comparing the
  inbox with how it was at the last look.
- `look` does everything at once when there is no earlier look to go on (the first time,
  after one failed, after Gmail renumbered All Mail), else only what changed.
- `FIRST_THREADS` inbox threads are kept from the first look; later ones come as they arrive.
  `Tail` holds the newest `MOST` inbox mails (an inbox nobody archives holds tens of
  thousands). The first search of a run asks for the whole inbox; later ones for
  `UID floor:*`, where the floor lies `SPARE` mails below the tail, so a mail that moves up
  into it is known at once. When fewer than `MOST` are left above the floor, the same look
  searches the whole inbox again: once per `SPARE` mails lost, not at each. A UID range ending in `*` always takes in the newest
  mail, even one below its start, so what is below the floor is dropped from the answer. A mail
  pushed past the window has not left the inbox, and is still told in the look that pushes it out, so
  what changed in it meanwhile is not missed. The first look tells the shell to list again every `SHOWN_EVERY` threads.
- What left the inbox stays in `Tail.left` until its thread was looked at, so a refusal or a
  dropped line can't make it forgotten.
- `Refusals`: a search or fetch Gmail answers with NO or BAD (`imap::Declined`) ends the look at
  that one thread, not the whole look. The thread goes into meta `refused threads` (`thread:uid`,
  the uid being `arrived_after` at the first refusal, so its new mail still notifies) before
  `modseq` moves on, and once more after the drafts, whose threads may be outside the inbox. It is
  asked about once per look, and is forgotten once a look at it succeeds. The look
  still ends in the refusal, so `serve` tries again after `RETRY_AFTER` to `RETRY_AFTER_LONGEST`.
  More than `MOST` refusals in one look mean Gmail refuses in general: the look's place is not
  saved and the whole look is done again later. A refusal never takes a thread out of the store.
  When Gmail refuses a thread's missing mails together they are fetched one by one, the newest
  first, so the good ones are kept once and not downloaded again at every try. After
  `REFUSED_IN_A_ROW` it is Gmail holding back, not one sick mail, and the rest is left for the
  next look; so is the one by one of the threads after it (`Gm.holding_back`), until a mail
  comes through again. A refused mail or draft holds up nothing else of its thread: unread count, labels
  and what left it are brought up to date first, unless nothing of the thread is kept yet.
- `look` answers `Ok(Some(refusal))` when only some threads were refused. `serve` then still reads
  whom you wrote to when that is due; after an `Err` it asks Gmail for nothing more.
- A mail is known by its Message-ID, whatever UIDs Gmail gives it, so a first look cut short
  goes on where it stopped instead of fetching every mail again; the list fills in as it goes.
- Meta `newest uid`: a mail above it is new, one below it only changed (an old thread
  starred, labelled, or moved back to the inbox elsewhere). The first look of a run (`inbox`
  empty) also catches what left the inbox while the daemon wasn't running.
- A thread's look covers: its mails (whole, those kept from a search too), which are read,
  starred, in the inbox, in Primary, its labels, and the answer being written in it (a draft
  is never one of its mails).
- An answer sent from here is kept before Gmail has its copy (gmail_id 0); once Gmail does,
  `note_gmail_id` records it, so it can be told apart from one Gmail doesn't have yet. Such an
  answer is not forgotten when the thread no longer lists it.
- A thread with nothing unread, or that left the inbox, loses its notification.
- `reread`: mails kept before mails were read as now (meta `shape` < `mail::SHAPE`) are read
  again, `REREAD_EVERY` per exchange, each batch its own job so what the shell asks goes in
  between; only their text (`REREAD_BYTES`), not attachments. A thread opened meanwhile is
  read again whole as it opens.
- `mark_seen` (opening a thread, "Mark as read") puts \Seen on the whole thread: one search, one
  change. Only for a thread in `refused threads` it asks for the headers too and leaves out the
  mails the store doesn't hold: nobody saw them, so they stay unread, on the phone too, and notify
  once they come. If Gmail refuses those headers, nothing is marked. Such a thread still counts as
  unread after it was opened. The shell does not ask again for that: it sets its own count to 0 as
  it sends MarkRead, and only a new message or opening the thread anew raises it, never the count
  the daemon tells meanwhile.
- A mail Gmail refused in a look that was not saved (more than `MOST` refusals, a lost line) is not
  known as refused, and neither is one it answered with an empty body: opening marks those read.
- `change_newest`: marking a thread unread marks its last mail. `uids_of` expects one UID in
  All Mail unless Gmail holds a copy twice.
- Tests of a whole look use `stand_in::signed_in`: a `Gm` whose working connection
  ends in a made-up mailbox. Built for tests, `imap/wire.rs` is a pipe in memory and never dials. No mail in it is Primary, so no test ever sends a
  notification to the desktop it runs on.

## Reading a mail (`mail.rs`, `quote.rs`, `layout.rs`)

- A mail is read out of its RFC 5322 form once: the body as text in the store's message, the
  rest (recipients, cleaned HTML, attachments, what it answers) as the message's raw JSON.
  The fields are persisted, so renaming one breaks kept mails.
- `SHAPE`: how mails are read now; a mail kept from an older reading (before the quote was
  cut off, before layout tables were read as blocks) is read again. `Mail.shape` holds it.
- `gmail_id` is Gmail's own id; 0 for an answer sent from here that Gmail hasn't filed yet.
  Ids: the Message-ID, else `gmail-<id>` (an old mail sent without one). `bcc` is whom it went
  to unseen (only your own mail or a draft says). `text` is the readable body above its quote
  (text/plain, else the HTML as text), kept in the store's text, not in the JSON. `html` is
  the cleaned HTML above the quote, empty for a plain mail. `quote` and `quote_html` are the
  history it quotes, empty when nothing was cut off. `references` is what it answers, oldest
  first. `shallow`: brought in alone by a search or folder, the rest of its thread wasn't
  looked at. `partial`: only the start was fetched. `attachments` are (file name, type,
  bytes). `read` takes `gmail_id` and `arrived` as stand-ins for a missing Message-ID and
  Date.
- A mail is a stranger's input, and what ends the process while one is read (a stack
  overflow, `MemoryMax`) can't be caught: the changes look saves its place only at its end, so
  the same mail would be fetched at every start until systemd gives up. `reading` therefore
  marks each mail in the store's meta before reading it and takes the mark off after. One left
  marked `TRIES` times is kept by its headers alone (`UNREADABLE` as its text); `SHAPE` is in
  the mark, so a newer reading tries again. An unreadable draft is never kept as the thread's
  draft: its notice would be saved over the real one. `TRIES` stays under the unit's
  `StartLimitBurst`, and above 1 because a logout can cut a reading short.
- `Parsed` takes a mail apart part by part when it goes: `mail-parser` holds a forwarded mail
  inside its part, and dropping about 16,000 of them inside each other (0.5 MB) overflows a
  worker's 2 MB stack.
- `original` is the mail as its sender wrote it, as a page: HTML untouched but for scripts (a
  page from a mail never runs any, a CSP says so), or its text kept as is.
- The HTML cleaner keeps what Qt's rich text draws and nothing that reaches out: no images, no
  styles (only whether something is hidden, for `layout`), no scripts, links only to the web
  and to mail.
- A thread's name is its subject without the answers' marks ("Re:", "Fwd:"), "(no subject)"
  for none.
- Quote cutting, so the quote can fold under the mail's own words. An HTML mail is cut by the
  marks each program leaves: Gmail's `gmail_quote` classes, a `blockquote type="cite"`,
  Thunderbird's `moz-cite-prefix`, Yahoo's and Proton's quote classes, and Outlook's header
  blocks (ids such as `divRplyFwdMsg`, `appendonsend`, class `OutlookMessageHeader`, or a
  div/p/hr whose text opens with "From: ... Sent: ... To: ..." in a few languages, or
  "-----Original Message-----"). A plain mail is cut at its "On ... wrote:" line (also
  German, French, Spanish, Italian, Dutch, Portuguese forms) followed by `>` lines, at an
  Outlook-style "From:/Sent:/To:" block (with its ruler line above), or at a forwarded-message
  line.
- Nothing is cut where nothing would be left above the cut, where words sit between two
  pieces of the quote, or under the quote (the answer is written inline: it is all the mail's
  own). A quote followed only by a `-- ` signature still folds. A Gmail quote mark ends at its
  element (the mail's words may follow it); an Outlook header mark takes everything to the end.
- A mail with HTML is cut where its HTML is, so the two halves show the same thing; the
  text/plain part is used only when it cuts too (`plain`), otherwise the HTML is turned to
  text. Tags inside comments, `style`, `script`, `title`, `textarea` and `xmp` are not tags.
- `layout` works on ammonia's output, which is well formed (every element closed, text
  escaped, attribute values in double quotes); the parser relies on that. Qt rich text gives
  nested tables only the width their words need, so a cell nine tables deep ends up one letter
  wide, and newsletters are laid out with tables. A table stays a table only when it holds
  data: a row with two or more cells and no table inside it. Everything else becomes blocks (a
  cell keeps its alignment). Dropped: blocks holding nothing to read (links around images,
  spacer cells; inline spacing such as a span of spaces stays), and what the sender hid with
  `display:none`. Empty cells of a table that stays keep their columns.
- `layout` walks the tree by recursion, which 4,000 nested elements (a 20 KB mail) overflow on a
  worker's 2 MB stack, and the HTML parser searches its open elements for each new one, so time
  grows with the square of the depth. `quote::split` therefore treats HTML nested past `DEEPEST`
  as none: its text is shown. Real mail stays under 30, long reply chains nest two or three
  elements per answer. `nesting` finds the depth with the cleaner's own parser and stops at the
  limit; counting tags would call a mail deep that only leaves its `<p>` or `<li>` open. It also
  stops when the parser makes more elements than the mail has bytes: open styles are repeated in
  every paragraph. Nothing here may read on to the mail's end once per tag: the
  quote finder looks at most `HEADER_WINDOW` past each.

## Sending and drafts (`send.rs`, `drafts.rs`)

- Mail goes out through Gmail's SMTP with the same app password. Gmail files its own copy in
  Sent; an answer's copy is kept at once under the same Message-ID, so the copy Gmail files
  finds it there. Gmail takes 25 MB of attachments in one mail.
- A new mail waits up to `FILED_WITHIN` (looking every `LOOK_EVERY`) for Gmail to file it,
  then brings in the thread; it answers "" when Gmail had not filed it in time.
- An answer goes to the sender, or to whom they asked answers to go to (Reply-To); with
  everyone also the rest it went to, never you. If the mail was yours, it goes where it went.
- A draft keeps its Bcc (the envelope is only you) and may go to nobody yet. References are
  the mail's own references plus its id, without Gmail's made-up ids (`GMAIL_ID` prefix); such
  an id is never put in In-Reply-To.
- The quoted answer is built as Gmail quotes it ("On DATE, NAME wrote:" and `> ` lines, the
  answered mail's own quote included).
- A draft is the answer being written in a thread, or a new mail not sent yet, kept in Gmail
  as a mail in Drafts (so it is on the phone and the web too). A thread holds one: saving
  again replaces it, sending drops it. A draft is never one of a thread's mails; the thread's
  `draft` holds its text, and a mail that is only a draft so far is a thread of its own (kind
  "mail-draft").
- Gmail keeps a mail expunged from Drafts (or All Mail) archived or in the bin as the
  account's IMAP settings say, so a draft replaced or dropped is moved to the bin and deleted
  from there: no copy is left anywhere.
- Gmail files a mail appended to Drafts in All Mail at once, mostly; when it is not the newest
  there, it is searched for `FIND_TRIES` times, `FIND_EVERY` apart.
- The store's meta `draft:CHAT` holds the Gmail id the thread's draft was read from; `check`
  compares every draft in the account with it (two exchanges at most), so drafts written, sent
  or thrown away elsewhere are noticed.
- An answer's To, Cc and subject are the answer's own (as Reply makes them) unless given;
  typed addresses that are not addresses (yet) are left out.

## Search, folders, labels, people

- Threads found by search or folder come into the store shallow: the newest found mail of
  each, in a few exchanges however many there are (a thread looked at whole takes four). A
  thread is looked at whole once it is opened (`want`), asked about once a run: a thread the
  store holds whole stays so, the changes look sees to that.
- A found thread Gmail refuses while it is looked at whole goes into `refused threads`
  (`Refusals::add_found`), wherever it is: `shallow` is off by then, so opening it again would
  not ask. It leaves the list as any other does, once a look at it succeeds or finds it gone; while
  Gmail refuses it, it stays. Found threads are added only while fewer than `MOST_WITH_FOUND`
  threads wait, so that they alone never make a look go over `MOST`. One that finds no room stays
  as it is until something in it changes.
- One search brings: one search, one fetch of where the newest found mails are, one fetch of
  the newest of each new thread, one search of which are in Primary. A search finds every mail
  of a long thread, hence `MAILS_PER_THREAD`. A thread is partly here when some mails came
  from a search (or only its start did, or they were read before mails were read as now), or
  only its draft is here.
- A label's folder id is an FNV-1a hash of its name above `FIRST_LABEL` (1000), so it is the
  same across runs and the shell can keep it without it being written down anywhere. Folders
  1 to 4 are Starred, Sent, Drafts, Important. The folder list needs no IMAP: Drafts counts
  the drafts, a label its threads with something unread that the store holds. Labels are
  listed again at most every `LIST_EVERY` (10 minutes), so a label made on the web shows
  within it.
- A thread's labels shown are the account's own (not \Inbox, \Sent...), by name, sorted,
  filtered to the listed ones once it's known what those are.
- Whom a new mail may go to: everyone kept mail came from or went to, and everyone the account
  wrote to (headers of the newest 2000 sent mails, read once a day), the ones written to most
  first. Asked as an address is typed, so answered from the store alone. Automated senders
  (noreply, mailer-daemon, bounce, notification) are not people to write to.
- Attachments and originals are files in the cache, fetched whole from Gmail the first time
  one is asked for, each mail in a folder of its own (named by a hash of its id, which can
  hold any character). A file is written beside its place and moved in whole, so a fetch cut
  short never leaves half a file. A sender's file name is made safe to be a file's, and cut to
  the 255 bytes a name may have, its extension kept.
- Gmail's notifications are a thread's, as `chat_notes` has them, titled with the sender.
