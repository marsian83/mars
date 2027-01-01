# The hub

Every topic's current value, every client, and the fan-out between them (INTERFACE section 2).

## Publishing

- Modules publish whole values; the hub turns them into merge patches (state) and list ops
  (list), counts `seq`, and queues the change for each subscriber. `edit_list`
  (row_edits.rs) is the one exception: a module that keeps its list's order itself (files'
  folder views) sends positional `RowEdit`s; the hub applies them in place, turns a replace
  into an `update` patch (none if the row is the same) and merges neighbouring inserts and
  removes into one op each. A list still held by a queued snapshot is copied outside the lock
  first, so the edit under it stays short.
  A change published before a reply is written before it: both go into the client's one
  outbox queue, the change synchronously under the hub lock. That is all core promises. A
  module that hears its new state later (another daemon's signal, its own loop's next turn)
  replies first, and a topic marked dirty under back-pressure gets its fresh `snap` after
  replies queued meanwhile. The ui's Switch keeps a flip until the topic moves, so it
  doesn't depend on the order.
- A topic's value is an `Arc<Value>`. `set_list` takes the old list under the lock, diffs
  outside it, and commits only if nothing moved meanwhile (same `Arc`, `seq` and followed-ness),
  else diffs again; so a 40k-row folder's diff never holds up other modules.
- A list snapshot is an `Outgoing::List` (outgoing.rs): the list's `Arc`, not a line. The
  client's writer cuts it into parts of about 256 KiB as it drains (`snap` + `more`, then
  `rows`, INTERFACE 2.3), outside the outbox lock, halving a part over 1 MiB. A list change
  that is one `reset` or whose line is over 1 MiB goes out as such a snapshot instead.
  `forget` (unsub) drops the topic's queued snapshots; a part cut meanwhile is kept only if its
  item is still at the front (`is_same` and `sent`). Never drop one on a new snap: the changes
  queued after it would land on a half-sent list. A change that is a snapshot while another
  is queued (`lists > 0`) marks the topic dirty instead, and the dirty catch-up waits for
  `lists == 0`: snapshots aren't counted in bytes, so this is what bounds a slow reader.
- Core's own topics are ready at once. A module's topics are placeholders (`ready: false`)
  until its first publish, which sends everyone a fresh snapshot, not a patch against the
  placeholder. A module that stops turns its state and list topics back to `ready: false`.
- A publish to a topic with arguments that nobody follows any more is normal (its module
  hasn't heard `topic.close` yet) and only logged at debug.
- Verbs go by their prefix (`module.verb`); `ui.*`, `prompt.*` and `core.*` are core's.

## Locking

One hub lock, never held across an await and never while module code runs. Lock order: the hub,
then a client's outbox. A poisoned lock is a bug: nothing panics under it; if one is
poisoned anyway the core exits as after a panic and systemd starts a clean one.

A lock, not an owner task with messages: every module task, every connection's reader, the
listener and the front door call the hub synchronously and some need its answer at once
(`get`, `mailbox`, `prompt_add`'s id, `follow`). Publishing must stay synchronous so a change is
queued before the reply that follows it; replies go straight to the client's outbox, so a hub
task would let a reply overtake the change it answers. Critical sections are short map updates.

The outbox and mailbox locks are the insides of two queues no tokio channel provides: the
outbox coalesces streams and drops changes for a dirty topic, the mailbox replaces a queued
latest-wins command in place and is drained when its module restarts.

## Clients

- A second ui (or locker) replaces the first, which gets `bye why=replaced`. `welcome` is the
  first line queued.
- `Hub::subscribed(topic)` is a watch that is true while any client follows the topic, for a
  module whose work only matters while someone looks (activity). Topics with arguments get
  `topic.open`/`topic.close` instead.
- `Hub::watch(client, topics)` follows topics inside core for a client (an extension's session):
  it counts toward `subscribed` and opens topics with arguments, like a subscription, but sends the
  client nothing; changes come through the returned `Follower`, values through `published`. It
  hands back the names it couldn't watch (`ui`, and topics core lacks).
- A closed connection takes its subscriptions and its part of `ui.shown` with it; prompts stay
  (they live in core, not in the module or the ui, so a restart or reconnect loses none).
- Only the active ui may follow `ui` (INTERFACE 2.5). A `ui.*` event with no ui connected waits
  up to 5 s for one (2.10). Only the ui's and the locker's surfaces count for `ui.shown`.
  Its `ui` turns true as a ui connects, before it says what it shows (polkit waits on it).

## Back-pressure (outbox.rs, INTERFACE 2.7)

Core never blocks a module on a client: publishing only queues. Queued list snapshots hold the
list, not bytes, and don't count toward the limits. Over 4 MiB queued, state and
list changes are not queued and the topic is marked dirty; streams keep only their newest
unsent value at any size; events and replies always queue. Once the writer drains under 1 MiB,
every dirty topic gets one fresh `snap`, so a slow client catches up with the present, not with
history. Over 32 MiB, or a write blocked for 10 s: `bye why=lagging` and the connection closes;
the client reconnects. Lines are written in batches of about 64 KiB, one syscall per burst.

## Prompts (prompts.rs, INTERFACE 2.9)

Rows (never a secret in them) in arrival order, each with the module that owns it so
`prompt.answer` reaches it. Fields can't change a row's id. A module that stops (fails or panics) takes its rows
with it: their answers would reach nobody, and a sheet over a dead row would never close.

`build_id` is `MARS_BUILD` at compile time, else the crate version.

`hub_declaring(id)` (feature `test-fixtures`): a hub with one mailbox, for tests.
