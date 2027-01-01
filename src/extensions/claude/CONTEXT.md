# claude: the Claude Code sessions, and going to them

An extension (modules/ext/CONTEXT.md in core, INTERFACE 3.25i): `mars-ext-claude` is its `run`.
It links only `core/mars-ext` (helpers shared with core under `mars_ext::util`), nothing else of
core's code. Its own cargo workspace (`[workspace]` in `Cargo.toml`), with core's lints copied
in. Goldens in `goldens/claude.jsonl`.

## The program and the wire

- `main.rs` takes the socket systemd passed (`Listener::from_systemd`), accepts one connection,
  serves it until core hangs up, then exits 0; the socket unit starts a fresh run on the next
  connection. Logs go to stderr (the journal), at info unless `MARS_EXT_LOG` says otherwise.
- `serve(core, events, &places)` (lib.rs) is the whole program; tests drive it over
  `mars_ext::connect` on a socket pair.
- Published (core names them `ext.claude.NAME`): `sessions` (list), `summary`, `popup`,
  `remote_control` and `usage` (states).
- Its verbs (`Event::Call`, op without prefix): `jump`, `mark_seen`, `later`, `lid_awake`, and those
  the desk answers (below): `remote_switch`, `remote_trust`, `remote_allow`, `remote_chats`,
  `remote_resume`, `sign_in`; codes
  `bad_request`, `failed`, `unknown`. A running extension always acts: a dev core never starts
  one.
- Followed core topics (`Event::Topic`, sent whole on connecting and on each change, `null` while
  unpublished, kept in `CoreTopics`): `hypr.clients` (rows `{id: address, class, title, pid,
  focus_history, ...}`), `hypr.active` (`{window, class, title, fullscreen, pid}`),
  `arrangement.lid`, `internet`, `region` (`hours24`, for when a limit resets), `session`
  (`{locked, ...}`).
- Core commands it calls: `hypr.focus_window {address}` (jump), `spawn.cmd` (a terminal, desk),
  `power.inhibit`, `power.release` (awake). The hold belongs to the connection: core drops it when the connection ends, so a
  crash or an exit ends the hold, and while connected it lasts until released (so nothing
  watches `power.inhibitors`).
- Shown (`Event::Shown`): the panel is `ext.claude.panel`, the bar tooltip `ext.claude.tooltip`.
- Hooks are answered at once by a front task (`answering_hooks_at_once`) from the known kinds
  the loop last shared (`KnownKinds`): core waits only 200 ms for an answer, and the loop may be
  reading transcripts or waiting on core. Calls and everything else go on to the loop, in order.

## Places (`Places::from_env`)

- Claude's folder: `$CLAUDE_CONFIG_DIR`, else `~/.claude`.
- Its own folder (`state`): `$RUNTIME_DIRECTORY` (the unit's `RuntimeDirectory=mars-ext-%I`,
  kept between runs), else `$XDG_RUNTIME_DIR/mars-ext-claude`; made when missing. It holds
  `claude-seen.json` and `lid-awake`. The unit can't see `%t/mars-shell`, so nothing goes there.
- `$XDG_STATE_HOME/mars/claude/remote-folders.json`: the Remote Control folders. It must outlive a
  reboot, so it is not in the runtime folder.
- Claude's own `.claude.json`: in `$CLAUDE_CONFIG_DIR` when that is set, else in the home folder,
  beside `~/.claude` and not in it. Only read, never written.
- The runtime dir (`$XDG_RUNTIME_DIR`): where VS Code's `vscode-*-main.sock` files are.
- The XDG data dirs: where VS Code's desktop entry is found for its icon.

## How it follows them (no polling)

- inotify on Claude's `sessions/` (made when missing: Claude Code never run yet); a burst is
  read once, 40 ms after it starts. The watch on `~/.claude` beside it tells the desk (below) when
  `.credentials.json` changes. When `sessions/` or `~/.claude` is deleted or moved away, its successor is
  watched, at once or within 30 s. It isn't made before that: `rm -r ~/.claude` may still be running.
- A pidfd per session's process, readable the moment it exits: a crashed session's file stays
  behind, and the session still leaves the list at once.
- The seen times (`claude-seen.json`: session id -> the status time you saw, 0 for a session
  noticed but never seen), in its own folder, which only it writes: read at start, written when
  they change.
- While the panel or the tooltip (the pointer resting on the bar's indicator, whose tooltip says
  the times and steps too) is shown: the transcripts of sessions at work (their step, at most
  every 400 ms) and the times every 30 s.

## Facts from Claude Code's files

- `sessions/<pid>.json`: a file without a pid is skipped. One caught mid-write (unparsable)
  keeps the session it was, if it was one. `kind` other than `interactive` (`claude -p`, the
  SDK) and `spare` sessions aren't listed. Times are ms; they are divided by 1000 into float
  seconds (goldens compare them).
- A pid can be reused: the session is alive only while field 22 of `/proc/PID/stat` (start
  time) equals the file's `procStart`.
- The transcript is `projects/FOLDER/<id>.jsonl` (FOLDER: the cwd with every non-alphanumeric
  as `-`), else that file name in any project's folder.
- Only the last 256 KiB of a transcript is read: Claude rewrites the title line every few
  turns, so the latest is near the end. A read of exactly 256 KiB drops its first line even
  when nothing was cut.
- The step: scanning back, the first non-sidechain assistant line with a `tool_use` gives it;
  a user line that isn't a `tool_result` first means "" (your message came after any step).
- The title: your name for the session (`nameSource: user`), else `custom-title`, else
  `ai-title`, else your last message's first line, else "New session" for a fresh one (idle
  within 2 s of starting), else the folder.

## Rules

- String rules as the goldens record them (`mars_ext::util::py` and `age`): lengths in code
  points, whitespace including U+001C..U+001F, non-string JSON values as text (lists and objects
  come out as JSON: tool inputs don't hold those where a string is read), truthiness.
- A session already done for 30 min when first noticed counts as seen (not news). That a session
  was noticed is kept in the seen file, so a restart leaves unread ones unread.
- `waiting` for `dialog open` is what Claude Code writes both for a menu you open (/model, /help)
  and for notices of its own ("Session paused"). From idle it is your menu: the session stays
  idle, and opening and closing it read the chat. Out of a turn it asks.
- A turn that ends while its chat is in front of you is read at once.
- One row per chat: `claude --resume` of an open chat gives two session files with one id. The
  one that waits is kept, else the one that works, else the latest.
- `asked` counts each change into needing you; `questions` those that are a question.
- List order: asking you (longest waiting first), then finished and unseen, then working, then
  the rest (latest first in each); ties by pid.
- VS Code's icon: the `Icon=` of its desktop entry, found by every name it has shipped under
  (the first readable file per name in the data dirs' `applications/`, skipped when `Hidden`),
  then `com.visualstudio.code`.

## The verbs

- `jump {id}` -> `{found}`. A VS Code session: the window whose `[SSH: host]` title names the
  session's host (none in the title for a local session) showing the chat, else the one used
  last on the cwd's deepest folder that names one, else the only VS Code window. Then `code
  --open-url vscode://anthropic.claude-code/open?session=ID`, only if the running VS Code's
  `vscode-*-VER4-main.sock` exists in the runtime dir (VER4: the first 4 characters of the
  version in its `product.json`; a version that can't be read counts as reachable). A terminal:
  the window whose pid is an ancestor of the session's; several: the one whose title holds the
  session's title, else the used last. A
  terminal session of another machine has no window here (its pid isn't here). A session started from
  the Claude app has no window either, and none is looked for: the terminal its server runs in has nothing to
  do with the chat, no open terminal can switch to another session, and VS Code (2.1.358) leaves
  transcripts with the entrypoint `sdk-cli` out, so its link opens an empty new chat instead. Without a window, the session's page opens in the browser
  (`https://claude.ai/code/session_...`, from the session file's `bridgeSessionId`, there while the
  session has Remote Control). Without that id too: `found: false`, nothing focused or started.
- `mark_seen {ids}`: finished sessions get their status time written to the seen file
  (temp file + rename). Entries stay when a session leaves the list: an SSH link that drops brings its
  sessions back, and the file goes at each boot.
- `later`: the pop-up's Later.
- `lid_awake {on}`: the lid toggle (below).

## Remote-SSH sessions (`remotes.rs`, `link.rs`)

- A VS Code window titled `... [SSH: host] ...` runs Claude Code on that host, so its session
  files live there. One `ssh -T -F CONFIG -o BatchMode=yes -o ConnectTimeout=15 -o ServerAliveInterval=30
  -o ServerAliveCountMax=3 HOST "bash -c '<remote_script.sh>'"` per host with such a window; the
  script loops once a second there and sends only changes (`L` block: `S pid starttime body` per
  session file, `-` for a dead process; `T id` block: the transcript's last-title/prompt/step
  lines), ending when stdin closes (the link dropped = killed on drop). Only bash, awk,
  coreutils. `TAIL` in the script is the 256 KiB read size. No password prompts (BatchMode): an
  unreachable host shows nothing and is retried after 10, 30, 60, 120, then every 300 s (a
  connection that delivered anything resets to 10 s; the first retry after a silent failure is
  30 s).
- CONFIG is `~/.ssh/config`, or `none` without one: `InaccessiblePaths` puts this program in a user
  namespace where root's files look like nobody's, and ssh refuses the system-wide config for it
  ("Bad owner or permissions"). `-F` skips that file and the check.
- Hosts come from `hypr.clients` (VS Code classes only), looked at on each change of it. A link
  stops when its last window goes. A host starting with `-` is never passed to ssh.
- A remote session is listed when interactive and not `spare`, and the process start time sent
  with it is non-empty and equals the file's `procStart` (when it has one). Its `Session.host` is
  the host; everything after (unseen, order, `asked`, titles) is the local code. No pidfd, no
  transcript watch: a new remote tail counts as the list changing the first time for a session,
  then only republishes while the panel or tooltip is shown (400 ms settle).
- Tests fake core's end of the wire (`tests/common`). `tests/claude_act.rs` also fakes `ssh` and
  `code` on PATH, so it is one test alone in its file; `tests/claude_sessions.rs` needs no PATH.
  Never point a test at a real host.

## Keeping the laptop awake (`awake.rs`)

- While a session on this machine works (a Remote-SSH one doesn't keep this laptop up), it
  holds sleep (`power.inhibit`) with `busy_text` as its why and the icon `mars-ext-claude`
  (`icons/`, installed into hicolor as an app's icon is: a still Clawd), which the lock screen
  shows; the hold ends when none works.
- `lid-awake` in its own folder is the lid toggle (shown as `summary.lid_awake`): with it on,
  the hold covers the lid too. It lasts one shut: when `arrangement.lid` goes from shut to open,
  the toggle goes off, held or not. An ask or a release that failed keeps the hold it had and
  is tried again at the next rescan or lid change.

## Remote Control and usage (`claude_code/`)

`desk.rs` is a task of its own: it runs `claude`, `systemctl` and `systemd-run`, which may take
seconds, and the session list never waits for them.

- Remote Control has two halves. A session's own is Claude Code's `remoteControlAtStartup` setting,
  which is the user's. A folder's is the server `claude remote-control`, which lets new sessions
  start there from the Claude app. Only the second is kept up here.
- A folder joins by a session or a server run by hand in it, is on until 14 days pass unused, and
  a choice made with its switch outlasts that. The home folder (Claude Code never saves its trust), what is
  above it, temporary folders, `$XDG_RUNTIME_DIR`, `~/.cache`, Claude's own folder and git worktrees never join.
- Each server is a transient user unit, `mars-claude-remote-HASH.service` (FNV-1a of the path, so a
  folder keeps its name), not a child of this program: a restart or an update of the extension must not
  end the sessions in it. `PartOf=mars-ext@claude.socket` ties it to the extension being on: core
  stops that socket when the extension is switched off or removed, and only then. Transient units
  are gone after a boot, so the first look starts them from the saved folders.
- `--no-create-session-in-dir`: without it every server also holds an idle session (about 120 MB
  beside the server's 77 MB). Its price: sessions of a server that is stopped are archived,
  so `--continue` can't bring them back.
- `OOMPolicy=continue`, or one build killed for memory would end every session of the folder.
- What `claude remote-control` does without a terminal (2.1.325): not signed in or an untrusted
  folder ends it with 1, a folder already served ends it with 69 after 45 s, and about 10 minutes without
  internet ends it too. So it is started only where it can serve (`Facts::step`), and systemd
  tries again from 5 s up to every 5 min for the rest. Coming online, opening the panel and signing
  in try at once. A running server is stopped only by its folder going off.
- Trust is inherited: a folder inside a trusted one is trusted. Trust and the one-time "Enable Remote
  Control?" (`remoteDialogSeen`) are Claude Code's questions to the user, so the buttons open them in a
  terminal; nothing here answers them.
- A server run by hand is a `claude rc` or `claude remote-control` process outside those units; a
  pidfd on it says when the folder is free again. Its folder is read by a `readlink` that
  systemd runs (`Units::folder_of`, once per server): `InaccessiblePaths` puts this program in a user
  namespace of its own, from which the kernel refuses `/proc/PID/cwd` of anything outside.
- Asking for the usage runs Claude Code in this extension's own folder, which leaves a session file for
  that moment: sessions there are left out of the list (`rescan`).
- A session started from the Claude app has the entrypoint `sdk-cli` (`from_afar`).
- `remote_chats {folder}` -> `{chats: [{id, title, sub}]}`: the 10 latest saved chats started there from the
  Claude app, by their last message. Read when a folder is opened in the panel, never kept. The running
  ones are the `sessions` rows with that `folder`, which the panel puts first.
  - A saved chat came from the app when its first `entrypoint` is `sdk-cli` and a message has the origin
    `human`: `claude -p` writes `sdk-cli` too, but no origin. A long chat's first lines may lack the entrypoint.
  - The file's own time is not the last message's: a server that stops writes to all its chats.
  - Claude Code names a project's folder after the path Claude ran in, so chats from before a move lie under
    the old path; they count while that path still leads to the folder (a link).
  - Nothing in a transcript names its claude.ai page or says it was archived there, so `remote_resume {folder,
    id}` opens a saved chat in a terminal (`claude --resume ID`, which finds a chat of any folder).
- Usage is asked of Claude Code (`get_usage`, a control request marked experimental), never of Anthropic's
  own address, so no login token is read here. It costs one short `claude -p` run and no
  tokens: when the panel opens (at most once a minute), when a session finishes (at most every 5
  min, for the bar's percentage), when a limit resets, and when the internet returns before any
  answer came. `five_hour` may be null: that limit is then left out.
- `week_gone` counts from the limit's own reset, 7 days back. The warning and critical levels come
  with the answer (75 and 90 when they don't).
- Sign-in is asked of `claude auth status` at start, when `.credentials.json` changes, when `~/.claude`
  was replaced and when the panel opens.
  An answer that doesn't come counts as signed in: the server finds out itself.

## Looked at (`looking.rs`)

- A chat in front of you for 1 s with the screen unlocked has been looked at: a finished one is
  read (the seen file), an ask leaves the card for good. While it stays in front, what it finishes
  or asks counts as looked at at once.
- At most one chat is in front (`jump::in_front`). VS Code: the focused window's active tab is its chat. A
  terminal: the focused window's process is the session's ancestor and the window's title, which is its
  front tab's, is the chat's name after its mark ("Claude Code" while it has none: `Tail.named`). Ghostty's windows are
  all one process, so the ancestor alone says nothing. A window that fits two listed chats (VS Code
  cuts tab names to 24 characters) shows neither: a card too many beats an ask missed.
- Worked out on each change of `hypr.active` and `session`, with the names last published (no transcript
  read), and after each publish. A chat can get its name without its session file changing, so a new
  title in front that fits no chat has the transcripts read again once, while a chat needs you or was in front.
- A chat in VS Code's own terminal has no title to go by: it is in front when the window is, unless a chat tab is. A spinner turning in the title doesn't start the second over.

## The pop-up (`popup.rs`)

- `popup` `{rows: [ids], summary, seq}`: the sessions that started asking (permission or
  question) since the extension started, each ask once: an ask is (id, status time). `seq`
  counts arrivals (the ui's Clawd waves on a new one). A finished turn gets none (the bar hops).
  A fresh run starts over, so asks already waiting when core connects are left to the bar.
- An ask is settled, and never comes up again, once it was on the card, looked at, or listed by the open
  panel. One that comes while its chat is in front, or while another window is fullscreen, is held
  back, and comes up as soon as it is neither.
- `later` and the panel opening clear the card; a jump that finds the window takes that row
  off. Clawd stays orange until answered either way.
- The `notify.incoming` hook (`{id, again, app, app_id, summary, body}`) drops Claude Code's own
  notification ("Claude needs your permission/input") when you already know of that kind of
  session's ask: on the card, or in front of you (`cancel`). Over fullscreen it stays (the
  center's call: `pass`). A Claude asking note with no known ask yet is a maybe (`wait`): the
  status file can land just after it. The manifest narrows the hook to the exact app names
  and ids of VS Code (Insiders too) and Ghostty, since core matches whole names; the substring
  matching in `popup.rs` then tells a terminal's note from VS Code's. A new sender goes in both.
