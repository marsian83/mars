# src/core

The ui's side of core's socket (core/INTERFACE.md section 2), exposed to QML as the `Core`
singleton and the `Topic` element. Nothing here knows a topic by name.

## Protocol facts the client follows

- One JSON object per line; a line over 16 MiB closes the connection (2.1). One read turn
  handles lines for at most 8 ms, then yields to the event loop and goes on next turn, so a
  big list's parts don't freeze a frame.
- A big list comes as a `snap` with the first rows, then `rows` parts with the same `seq`,
  appended at the end (2.3). A `rows` for another `seq` asks for a `resync` (none while one is
  pending), and so does a `set`/`list` while parts are due (`partsDue`). A first load shows the
  rows as they come and turns `ready` at the last part; a topic already ready keeps its old
  rows on screen and gathers the new ones in `heldRows`, then resets once.
- `hello` / `welcome` with the protocol version (2.2). Another version: exit status 3, which
  the systemd unit doesn't restart on; `bye` with `why: proto` does the same, `replaced`
  (another ui took over) exits 0, any other `bye` is followed by a close and a reconnect.
- Topic kinds (2.3): `state` (merge patches, RFC 7396: objects merge, null deletes a key,
  anything else, arrays too, replaces), `list` (keyed ops by index: insert, remove, update,
  move, reset), `stream` (latest value), `events`. A `set` or list op whose `seq` isn't the
  last one + 1, or an op that doesn't fit, asks for a `resync`.
- `move` takes the row out at `from` and puts it so it ends at `to` (a splice); Qt's
  beginMoveRows wants the destination before removal, hence `to + 1` when moving down.
- Families: a topic `name/ARG` is in the catalog as `name/*`.
- A snapshot with `ready: false` is a placeholder; `Topic.ready` stays false until a real value,
  and while the link has been down a second (`Core.stale`, 2.8).
- Reconnects (2.8): 50 ms, doubling to 1 s. Every followed topic is subscribed again and its
  fresh snapshot replaces the cache; the last state stays drawn meanwhile.
- `ui.shown` (2.6) carries the full set of shown surfaces, on every change and after each
  welcome.
- Subscriptions asked for in one turn of the event loop go out as one `sub`; every `Topic`
  naming the same topic shares one `TopicData`, and the last one gone unsubscribes.
- A reply's id starting with `s` answers a `sub` and is dropped; commands use `c` ids. An `err`
  with no pending caller is logged.
- `call` before the welcome answers the callback with `{code: "disconnected"}` on the next turn.
- A list topic's rows reach QML through `RowModel`: one role `row` (the row object) and
  `rowId`; an update re-sends the row (dataChanged), so delegates' bindings on `row.field`
  follow.
- `Topic.list` is the list topic's rows as a plain array and notifies once per message that
  changed rows (on `settled`, never between its ops: each notify copies every row) and when the
  topic's name changes: a binding on it follows the rows without a counter. `Topic.rows` is for
  `ListView` models and per-row lookups: `RowModel.indexOf(id)` reads an id-to-index hash built
  on the first lookup after any change (first row wins on a repeated id), so a lookup per chosen
  row stays linear overall. `settled` comes once after all the ops of one message: what looks at
  many rows follows it, not the Qt signals, as one message can hold 256 ops and a rename is a
  remove and then an insert.
- A list grown by a longer limit is a new topic with a new, empty `RowModel`, and a view built on
  it rebuilds every row. `KeptRows` holds one model for the view and turns it into whichever
  model it is given by row id (`list_id`, else `id`), so rows in both keep their delegates. It
  follows its source on `settled` only, so it never shows half a message's ops. `KeyedRows` does
  the same for rows a panel puts together itself (the notification center's groups).
- `Core` in QML is a `CoreHandle`, one per QML engine, over the one `CoreClient`, which knows no
  engine (C++ hands it a `Reply` function). A reply becomes script values in the engine that
  asked (`scriptReply`) and is dropped once that engine is gone; one client-wide engine pointer
  would hand a second engine's callbacks the first engine's values, and dangle when it died.
  `Launch` is per engine for the same reason.
- `Core.logged(what)` is a reply callback that prints `what: code msg` for a failed call. Core's
  client already logs every failed command by verb; this adds the panel's own words.
- The client says hello with the role main.cpp gives it: `ui` for the shell, `ctl` for the
  Settings process, because core replaces the ui with each new `ui` hello. Only the `ui` role
  sends `ui.shown`.
