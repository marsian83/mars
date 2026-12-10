# store

The Store's core half: its window process and the relay to `mars-store serve`. Everything the
Store knows (catalog, pacman, AUR, jobs) lives in mars-store; core keeps only what must outlive
it or must not depend on it.

- Why a child on the helper wire, not D-Bus: only core talks to mars-store, and the child wire
  already gives ids, notes and `tell`, and turns a dead child into `failed` answers without
  touching the hub. D-Bus would add a bus name, activation and a second observe-mode gate.
- The backend lives while the window runs (started with it, or with an adopted window after a
  core restart) or while someone follows `store.job` (Settings > Drivers runs its installs
  through the Store without the window), and its stdin is closed when neither holds. Only a
  backend with the window gets the `catalog` call that lets it refresh the catalog, so Drivers
  never downloads it. Closing stdin is the only stop: mars-store
  finishes a running pacman job first, so it is never killed, has no parent-death signal and no
  idle exit (`Helper::spawn_program`). A mars-store still finishing a job when a new one starts
  holds the Mars lock, which the new one reports as stage `elsewhere`; the old one's notes are
  no longer applied (its follow task is aborted on close).
- One standing `follow` call carries every push. Its notes are `{topic, snap}` (a state's whole
  value), `{topic, set}` (a merge patch into a state) or `{topic, list}` (a list's rows), applied
  to the hub as they come. Only `store` and `store.*` topics are accepted, never core's own
  `store.events`, `store.badge` and `store.page`. Family opens and closes go down as `open {topic, args}` /
  `close {topic}`; the open families are remembered so a backend started later hears of them.
- A backend that dies while it is wanted leaves `store {backend: failed}` and is not
  restarted: the next `store.open`, `toggle`, `close`, a change of who follows `store.job`, or a
  command finding no backend while it is wanted starts one.
- The observe-mode gate is here, not in mars-store: `run` and `cancel` are refused before
  anything is sent, so a dev core with a real mars-store can't install. Every other verb only
  reads or writes the Store's own cache and state.
- `failed` codes are relayed when core knows them (backend.rs `KNOWN_CODES`, the contract's
  job codes and the hub's own); any other code becomes `failed`, keeping `msg`.
- `store.page {page, opens}` is core's too (never taken from the backend): `store.open {page}`
  names the window's page as `settings.page` does (`ui/qml/settings/CONTEXT.md`: a topic, not
  an event, as a window core starts isn't listening yet; `opens` so a core restart never moves
  it). The front door's `open store PAGE` and the undo notification (`undone`) use it.
  `store.toggle` names an empty page, so a window it starts never opens on the page an
  earlier `store.open` named.
- `store.badge` is core's so the bar's dot works with the Store closed: an inotify on
  `$XDG_STATE_HOME/mars/store/updates.json`, which `mars-store check` and every job write.
- Tests: `tests/store.rs` starts a test core with a stand-in `mars-ui` on PATH and
  `MARS_STORE_PROGRAM=tests/standins/fake_store.py` (honoured only by dev and test cores; a test
  core without it starts no backend, never the installed mars-store).
