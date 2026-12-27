# qml/design/calls: what the code can't show

What a control or page asked core, what is out, and what came back. Nothing here draws.

## Picks and calls

- `HeldPick` is the one way to show what the user asked for until core confirms it (Switch,
  PillRow, SliderRow, page cards and rows). `choose(value, act)` holds `value` (`shown`,
  `holds(value)`), calls `act(value, done)`, `done(ok, reply)`, and says whether it went ahead
  (a pick equal to `shown` sends nothing); a null `act` is confirmed at once. It lets go when the
  newest call fails, when `inEffect` (the topic) matches the held value, or, once the newest call
  succeeded, when `inEffect` no longer matches `before` (the topic at the pick: core may clamp or
  round what was asked). That last test runs on each topic change and at the reply, as the topic
  may move first; core doesn't promise either order. Both tests go through `matches`, so a
  publish that changes nothing the pick is about (Pointer's busy and progress, a new object
  each time) holds on. Picking back to `inEffect` while a call is out is sent too, so it
  supersedes. `matches(asked, inEffect)` for a topic of another shape (Pointer looks);
  `oneAtATime` refuses picks while one is unanswered.
- `NewestCall`: one call out at a time; asks made meanwhile wait, only the newest goes when the
  reply comes, so a slow write (SliderRow while dragging) never queues a backlog. A waiting ask a
  newer one replaces gets `done(false, { code: "superseded" })`; its pick is stale by then, so
  the HeldPick ignores it and nothing flickers.
- `InFlight` is a call with no chosen value (a file chooser, a sound preview, a wallpaper being
  tried): `run(about, send)`, `running` until the newest call's reply, `runsFor(about)`; a run
  for the `about` already running sends nothing.

## Asked from core near view (with scroll/'s `NearView` and `AskWhenNear`)

- `NearView` says whether an item in a `ScrollBox` is within `ahead` of the box's view
  (`viewTop`/`viewBottom`, and `topOf(item)`, where the item sits in the scrolled content), so a
  page never works out the window by hand. Settings' Fonts rows load their font by it alone.
- `CoreReplies` is one core verb's replies, one per set of arguments (the arguments are the key),
  each asked at most once at a time and kept until the owner goes. `AskWhenNear` is a `NearView`
  that asks it for its `args` when the item comes near, when the args change, and when core
  reconnects; a failed call is not a reply, so the next of those asks again. Its failure text
  (`failureOf`, not for `disconnected`) is kept until an answer replaces it. Settings is its
  own process and outlives core's restarts, which fail every call in flight.
- Each `AskWhenNear` works out its key once per change of `args` and is handed its own reply
  (`watch`/`unwatch` per key): a page of tiles neither copies the map nor re-reads it per
  arrival. Whole-map readers (`replyOf`, `failureOf` in a binding) follow `replies`, changed in
  place.
- A failure with the code `unreachable` means a server on the web didn't answer: `unreached` is
  true while the last answer to any ask was that, and `askAgain()` asks for exactly those again.
  `unavailable` is not that: it is also a module that is restarting.
- A reply names files core may delete later (a cache budget), while the UI still holds the
  path: `lost()` (the file failed to load) drops the reply and asks once more; `loaded()` (it
  showed) allows the next loss to ask again. Without that reset a picture lost twice in a
  session was never fetched again; without the once, a broken file would loop. An item with
  several files calls `loaded()` only when every one has loaded (`PointerCard.allDrawn`).

## `KeptTopic`

A `Topic` followed while `followed`, whose last answer stays (`keptData`, `keptList`, `known`) when it
is let go. For a page that comes back: it draws what it had at once and changes only what moved.
