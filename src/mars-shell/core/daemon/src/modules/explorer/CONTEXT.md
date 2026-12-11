# explorer

The file explorer's window process and `org.freedesktop.FileManager1` (INTERFACE 3.1q). Facts
the code can't show.

## One process for every window, gone with the last

- `mars-ui --app files` loads `panels/explorer/ExplorerApp.qml`; each request opens new
  windows in it (no tabs). It is not the bar's process: a big folder or an image decode can't
  drop the bar's frames, an explorer crash can't take the bar down, and whatever its models,
  thumbnails and pixmap cache held is returned by exiting, which a shell that keeps its heap
  can't do.
- No linger: the process quits as its last window closes, even while it owns the clipboard
  (see "Leaving with a copy"). The first window is a cold start of the process; add a linger
  only if that proves too slow.
- Started and watched with `settings::watched` (same lock-file adoption as Settings): a core
  restart adopts a running explorer, and the window process says `explorer.ready` again when
  it reconnects.

## Requests, ready and leaving

- Core can't see a client's subscriptions, so the window process says `explorer.ready` once
  connected (the ui client subscribes before it announces the connection). Until then
  requests are held for as long as the process runs: a cold start under load has no fixed
  length, and a timer that dropped them left a windowless process running. Only the newest
  16 are kept (an older one is dropped, logged). A process core
  started that ends before `ready` drops them (logged) and is not started again, so a mars-ui
  that dies at start can't loop; one that was ready once (it left) is started again for them.
- `explorer.leaving` comes as the last window closes, before `Qt.quit()`. Requests after it
  are held, and when the old process exits a new one starts for them. A request core sent
  before it saw `leaving` comes back from the leaving process as an `explorer.show` command
  (after its `leaving` on the same socket), so it is held the same way.
- `explorer.ready {windows}` names the prefix of the process's window tokens
  (`files-PID-`; any other shape is refused, as a shorter prefix would match other processes'
  windows); the module keeps it until the process says `leaving` or ends, then sends
  `fileops.windows_gone {prefix}` once, so questions of jobs from its windows stop waiting.
  A `ready` with another prefix sends it for the old one first. `ready` also adopts the
  process by its lock file when core isn't watching one (after a core restart, before any
  request), so a crash of it is seen and its jobs don't keep their lanes waiting.
- The activation token of the request that starts the process goes to its environment
  (`XDG_ACTIVATION_TOKEN`); later requests carry `token` in the event.

## Leaving with a copy

- A Wayland selection dies with the client that offers it, and cliphist only records history.
  So a window process that leaves while it owns a files offer puts it in `explorer.leaving
  {offer: {types, image, mark}}` (the `fileops.clip` types, the picture path and the mark it
  offered), and core hands it on as `ui.keep_files` on the `ui` channel. The resident shell,
  running anyway, offers the same bytes through ext-data-control (no focus or input serial
  needed) and drops them when another client takes the selection (ui/src/shell/CONTEXT.md,
  "Kept selection").
  Keeping the windowless process alive instead would hold its whole heap for as long as the
  copy lasts.
- Core checks the offer: only `fileops.clip`'s five types (`fileops::CLIPBOARD_TYPES`), a
  `mark` (the window process's unique offer id), and the picture must be a regular file (a
  FIFO or `/dev/zero` would hang or flood the shell's writer); a picture that isn't goes on as
  `""` (`HandOvers::with_safe_picture`). A picture on a mount that may stall
  (`fileops::mounts::stallable_top`, the path's text only) is never looked at and goes as `""`:
  the shell reads the picture on every paste, and a dead sshfs or phone would park its threads.
  Picture checks take turns (`checking_picture`, an async mutex whose owned guard the blocking
  thread drops when its stat returns), each within `fileops::mounts::FILE_SYSTEM_LIMIT` (2 s)
  counted from the hand-over, waiting included. Two hand-overs at once both keep their
  picture; a disk that hangs anyway costs one thread, and later hand-overs go without the
  picture after 2 s.
  The warning names the real reason (stallable mount, not a regular file, disk too slow, an
  earlier check stuck).
- Hand-overs are numbered as they arrive (`HandOvers::next_turn`); the picture check runs in a
  spawned task, so a later hand-over can finish first. `send_unless_overtaken` drops one older
  than the last sent, so a late older copy never replaces a newer kept one. The `mark` covers
  the rest: the shell takes the selection only while it is empty or still carries the mark's
  type, so another app's copy made in the hand-over gap wins.
- A cut already being pasted by this process is not handed on: nobody would be left to clear
  it when the move ends (ClipboardCuts), and the moved files would stay offered as a cut.
- A cut the shell keeps may be pasted by a later window process, which can quit or crash
  mid-move (a cross-device move takes seconds). So the window process says `explorer.pasting
  {job, types}` as soon as `fileops.move` answers a paste of a cut (ClipboardCuts.clearAfter);
  core follows `fileops.jobs` only while one runs, and a move that ends `done` without problems
  sends `ui.drop_files {types}`: the shell drops a kept copy whose every type has that text
  (same rule as ClipboardCuts in-process). Left open: a process that dies between
  `fileops.move`'s answer and that send (the same JS callback).
- The window process quits once core answers `leaving` (and any `show` it handed back), or
  after 2 s if core doesn't answer, so the offer is on the socket before the process (and its
  own offer) goes.

## The last folder used

- `explorer.went` from the window process; kept in memory and written to
  `$XDG_STATE_HOME/mars/explorer-folder` (one line) off the module task. Read once at start.
- A request with nothing usable opens there; a path that is no longer a folder falls back to
  Home, a place location (`trash:`) is used as is. The folder check gets
  `mounts::FILE_SYSTEM_LIMIT` (2 s, the picker's start-folder limit), then Home opens: a
  folder on a hung mount (sshfs, gvfs) blocks `stat` in the kernel. While a check is still
  running, the same folder waits on that same check (a `watch` the thread fills), another
  folder under its stallable mount top (`mounts::stallable_top`) opens Home without starting
  another, and any other folder is checked as usual. So stuck threads stay
  at one per hung mount (or hung local folder), and one hung mount never blocks the rest.

## Compressed files opened by name

`open explorer PATH` (what `Exec=mars-shell open explorer %U` of Files' entry runs, so
xdg-open, a browser's download list and a double-click's `handlers.open` all arrive here) takes
each `folders` entry that is a regular file whose name is a single compressed stream
(`archive::path::is_stream_file`) out of the request and starts `fileops.extract` for it
into its own folder with `on_clash: keep_both` and
`reveal: true`; no window opens for it. The job itself has Files select its output when it ends
`done` (fileops owns what it placed); a failure ends in fileops' notification, and a job that
couldn't start opens the folder with the compressed file selected. Any other `folders` entry that is a regular file and
not a browsable archive (an svgz, a text file) moves to `items`, so its parent opens with it
selected instead of a window "inside" a file. The test has a 2 s limit
(`FILE_SYSTEM_LIMIT`): past it the request opens as asked. FileManager1's `ShowFolders` and
`explorer.show` do not do this; they show what they are given. Files' entry also declares
the types, so a type that descends from one of them (svgz, gzipped fonts) with no app of its
own reaches Files through the lineage walk of `handlers`, and then opens as a path.

## FileManager1

- A live core asks for the name unless `settings.toml` has `[files] file_manager = false`
  (read once, at start). Off, the module opens no bus connection and its state says
  `name: ""`. Dev and test cores always ask for `org.mars.DevFileManager1`, `--allow explorer`
  too: a dev core taking the live name would leave the live core without it.
- One session-bus connection for the module's life: it must own the name to be found. It costs
  one socket and no wake-ups.
- Asked for with `AllowReplacement | ReplaceExisting`, queued: it takes the name from a file
  manager that allows it, else waits in the bus's queue (behind Nautilus, say) and gets it
  when that one leaves. One that takes it from core puts core back in the queue, so the name
  comes back when it leaves. `owned` follows `NameOwnerChanged` for the name, one ordered
  stream subscribed before asking, so the last signal read always says the truth.
- The activation file (`mars/.local/share/mars/dbus/org.freedesktop.FileManager1.service`)
  starts mars-core.service for a request sent while nobody holds the name. A user-level file
  shadows every other file manager's, so setup.sh copies it into
  `~/.local/share/dbus-1/services` only while the setting is on (removes it when off, then
  `ReloadConfig`); a switch takes setup.sh and a core restart. `com.marslinux.files.desktop` is the
  folder handler (setup.sh sets it).
- Callers ignore errors, so every method returns at once and drops what it can't use (logged).
  `smb://`/`sftp://` URIs are matched to `$XDG_RUNTIME_DIR/gvfs` mount names (host, share, user,
  port); listing that folder runs off the bus task with a 2 s limit, and only when such a URI
  came. Decoded parts that are `.`, `..` or hold a `/` drop the URI. The matching is
  `drives::uri_path`, which a paste of copied share URIs (`fileops`) reads too.
- A path that isn't UTF-8 is kept exactly, in the wire form of INTERFACE ("Paths"); the ui
  passes it on to `files.*` topics as it came.
