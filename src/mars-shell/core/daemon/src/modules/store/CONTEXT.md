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
- The search and its VAUR opt-in belong to the window. An empty query on window exit
  stops a backend kept for a job or a follower from repeating that search on the next
  package or catalog change. A close request can precede exit, and a toggle can raise the window.
- `store.plan` and `store.choose_aur` have three minutes for the package lists, AUR lookups, clones and dependency
  resolution. The optional VAUR check alone can take the usual 30-second command timeout.
- One standing `follow` call carries every push. Its notes are `{topic, snap}` (a state's whole
  value), `{topic, set}` (a merge patch into a state) or `{topic, list}` (a list's rows), applied
  to the hub as they come. Only `store` and `store.*` topics are accepted, never core's own
  `store.events` and `store.page`. Family opens and closes go down as `open {topic, args}` /
  `close {topic}`; the open families are remembered so a backend started later hears of them.
- `store.installed.firmware` is declared here like the other Installed lists and relayed the
  same way. mars-store reads it from fwupd only after the `watch_firmware` call, which core
  sends beside `catalog` only to a backend with the window, so a backend kept for Settings >
  Drivers never starts fwupd. `watch_aur` goes the same way: only a backend with the window asks
  the AUR what waits for Installed (an Update all plan asks by itself).
- Core watches the network (`util/online.rs`) while the backend runs and tells it each change
  (`network {online}`), so the Store's offline line and its disabled buttons follow the cable or
  Wi-Fi, not the last download that happened to fail.
- A new install has none of pacman's package lists: the image is built without them. Once the
  window is open and the network up, whichever comes second, a live core looks for a configured
  repo with no list and starts `mars-store-lists.service`, a root unit that only runs
  `pacman -Sy` and only while a list is missing; its polkit rule lets the person at the screen start it with no password. Nothing
  waits for it: mars-store sees the lists land, and `store-helper` stops it before a job, so the
  two never meet at pacman's lock, and fetches fresh ones itself before each install.
- Clients reach the backend only through `CLIENT_OPS` (mod.rs). `follow`, `network`,
  `watch_firmware` and `watch_aur` are core's own: a client sending `follow` would take the one note stream from core (the
  backend sends notes to the last follower), freezing every `store.*` topic and the Store
  naming's view of `store.job`.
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
- The update notification is core's, so a click on it opens the Store at Installed
  (`store.update_answered`). `mars-store check` decides when and asks for it with
  `store.update_waiting`, answered only when `notify` has answered, as the check remembers a
  notification only once it was posted; its key is fixed, so a new one takes the old one's place
  and `store.update_done` withdraws it. `firmware_only` changes only its words: the check
  decides, and a waiting firmware update never posts a second notification.
- `store.firmware_waiting {count}` is core's own (the backend can't set it, like `store.events`
  and `store.page`), mirrored from the file mars-store writes after each fwupd read
  (`../../../../store/CONTEXT.md`, "Firmware waiting"). Settings > Drivers follows it with no
  Store window, so it must not need the backend or fwupd: core only reads the file, when the
  topic gains its first follower and on each change (`StateFileWatch`, dropped when the last
  follower leaves). Nothing is published before the first follower (the topic isn't ready, never
  a made-up 0); between followers the last value stays and is read again at the next one.
- Tests: `tests/store.rs` starts a test core with a stand-in `mars-ui` on PATH and
  `MARS_STORE_PROGRAM=tests/standins/fake_store.py` (honoured only by dev and test cores; a test
  core without it starts no backend, never the installed mars-store).

## Who may start a firmware update

`store.run` that is anything but a stored plan's id alone (a firmware update is
`{kind: firmware, device, version, anyway}`; any `kind`, or a `plan` that isn't a string) is
accepted only from the Store window's own connection (`window_gate.rs`); `{plan: ID}` goes on as
before. The test is on `kind` because that is what mars-store acts on: `{plan: ID, kind: firmware}`
must not pass as a stored plan.

- Not a role gate: the Store window hellos as `ctl`, like every script, extension session and
  `mars-core-ctl`, and `ui` is the shell's alone. The window is told apart by its process.
- The sender is the connection's pidfd (`Hub::peer_pidfd`, taken with `SO_PEERPIDFD` at
  connect), never the pid SO_PEERCRED gave: a process can connect, hand the socket to a child
  and exit, and pids are handed out in order, so a program can wait for the window to get its
  old number. A pidfd whose process ended reads as no pid, so that sender is refused.
- Trusted: only the window this core started, while `Watched::Child` is unreaped. Its pid
  can't be another process's until core reaps it, and core reaps only in this task, so the
  sender's current pid equal to it is the same process. The check runs synchronously in the
  module's task for that reason. It also wants `/proc/PID/exe` to be the program core starts
  windows with (`watched::window_program`, canonicalized): a live core starts
  `$MARS_PREFIX/bin/mars-ui` by path, never through `PATH` (a planted `~/.local/bin/mars-ui`
  that execs the real one with `LD_PRELOAD` would keep the pid), and a window whose binary was
  replaced by an update (`... (deleted)`) is refused with "Close the Store and open it again".
- An adopted window (started before this core) is refused with the same words. Nothing core
  can read tells it from a copy another program started: `spawn.cmd` runs any argv as core's
  child, so `env LD_PRELOAD=x.so mars-ui --app store` while the Store is closed takes the lock
  file, and its exe, arguments, uid, parent and cgroup are all the real window's. A core restart
  is rare; reopening the Store is the price.
- Each refusal answers `blocked` and logs the pid and why. Core's own callers (Drivers) and
  extension sessions have no peer pidfd and are refused too.
- A kernel without `SO_PEERPIDFD` (before Linux 6.5, `ENOPROTOOPT`) gives no connection a
  pidfd, so no sender can be told apart: the module probes once when it starts
  (`peer_pidfd::kernel_support`), logs a warning, and answers every gated `store.run` `blocked`
  "This kernel is too old to install firmware updates from the Store.", not "Only the Store".
- What this is not: polkit (50-mars-firmware.rules) is still the wall; every install asks an
  admin's password. This only keeps other programs of the user from putting that prompt up in
  the Store's name, with a device and version of their choosing. A program that can ptrace
  the window (`kernel.yama.ptrace_scope` 0) or restart core with its own environment is past
  it, as PRIVILEGE-RULES.md's "What this does not stop" says.
- The gate is as strong as the window process's integrity. Yama's `ptrace_scope` 1 (Arch's
  default) keeps the user's other programs from ptracing the window or taking its socket with
  `pidfd_getfd` (both need ptrace rights over it); with `ptrace_scope` 0 they could, and would
  then send as the window.
- The password prompt names the Store only while a firmware job that passed the gate runs
  (`firmware_naming.rs`): the backend's pidfd goes to `requester::name_process` when mars-store
  answers that `store.run` with `{job}` (not on the request: a refusal such as `busy` while a
  package job runs starts nothing), and `requester::forget_process` takes it back once
  `store.job` shows that job `done`, `failed` or `canceled`, or shows another job or none after
  it was seen, and when the backend stops (its follow task ends or is aborted). The reply and
  the job's notes travel on different calls of the wire, so the follow task applies both: a job
  already ended when its reply arrives is never named. Package jobs, whose `{plan: ID}` any ctl
  client may run, are never named so: their pkexec prompt is named by cgroup, as for any
  process (util/CONTEXT.md, "Who is asking"). A program mars-store would start for the job
  (fwupdmgr) is not named either.
