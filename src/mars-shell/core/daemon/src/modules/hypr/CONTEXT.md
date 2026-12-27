# hypr: Hyprland's workspaces, monitors and active window, and going to them

Reads are `j/` queries. The acting verbs (`--allow hypr`) are the only other requests sent, in
Hyprland 0.57's Lua form (the old `dispatch NAME ARGS` and `keyword` are gone):

- `hypr.focus_window {address}`: `dispatch hl.dsp.focus({ window = 'address:0x…' })` (a window's row, a running app's or open
  project's Enter).
- `hypr.focus_workspace {num}`: `dispatch hl.dsp.focus({ workspace = 'N' })`.
- `hypr.move_window {address, num}`: `dispatch hl.dsp.window.move({ window = 'address:0x…',
  workspace = 'N', follow = false })`, the overview's drop of a window on another card (you stay
  where you are). Never merged: two quick drops are two moves.
- `hypr.run_binding {keys}`: `eval mars_run_binding("KEYS")` (keys JSON-quoted), 150 ms after it was asked: the launcher's layer has gone and the
  window the user was in has the keys again. hypr/shortcuts.lua keeps each binding's action
  under its keys, because Hyprland lists bindings but can't run one.

Hyprland answers `ok`; anything else is the error, given back as `failed`. An address must be
`0x` and hex digits, because it goes into Lua source. A three-finger swipe needs nothing here:
Hyprland's own `hl.gesture({ fingers = 3, …, action = "workspace" })` (hypr/input.lua) switches
the workspace; the gesture module only follows the fingers for the bar's pill.

`hypr.overview {monitor?}` (reading, works observing) answers the workspace overview's model: the focused monitor (or the named one), whether it is `focused`, its logical size
(transform swaps it), `reserved`, `active`, `rounding` (decoration:rounding), and
its workspaces above 0 plus the persistent 1-5 not on another monitor
plus the active one, then one `new` card numbered one past the last. A card's `label` is the
bar's, and `key` the digit the overview takes for it (null past workspace 10; `+` on `new`). Each carries its windows
(mapped, not hidden: a group's background tabs are hidden) at monitor-relative logical
positions, bottom to top: tiled under floating, older under newer (focusHistoryID), a
fullscreen one over the rest. `stable_id` is the window's ext-foreign-toplevel identifier. `opacity`
is how see-through Hyprland draws the window, which a capture of it leaves out: the Glass number
for its state (fullscreen, focused, the others) times the window rule's factor, or the rule's
factor alone when it says `override`, and 1 for a window toggled `opaque` (one batched `getprop` per read; when that fails the
windows keep the Glass number, the overview still opens).

A workspace in Hyprland's `scrolling` layout is a strip of columns running past the screen
edges (strip.rs). Its card carries `hidden {before, after}`: tiled columns (windows sharing an
x) not wholly on the screen, counted per edge; zero for other layouts, while a window is
fullscreen, and when `scrolling:direction` isn't `right` (the counts read x only). Each window
says whether any of it is `in_view`: Hyprland never sends a capture frame for a window wholly
off the monitor (its screencopy skips it), so the overview stops waiting for those.
`hypr.scroll_strip {side: before|after, monitor?}` (acting) brings the nearest such column on
that side fully in with `hl.dsp.layout('move ±N')`, N putting it `gaps_out + gaps_in +
border_size` from the edge (global values: a workspace rule's gaps or a side reserved area land
it a few px off, still wholly on screen). It is the overview's verb: the overview's layer takes
the keyboard exclusively, and Hyprland then refuses every window focus, so neither focusing the
column (nothing moves) nor `move`'s own focus of the middle column (whose fit could push the
wanted one out again) happens there; called with no such layer up, that refocus does happen.
Only the focused monitor's active workspace is reached, so it refuses another monitor.
`hyprctl clients` gives goal positions right after, so the reply carries the model read then and
`shift`, how far one tiled window moved (measured, so a clamp at the strip's ends shows true).

## Bindings

The Shortcuts page lists, changes, turns off and adds shortcuts; the launcher lists and runs
them. Truth is the user's `$XDG_CONFIG_HOME/mars/shortcuts.toml` (core's, next to
settings.toml); core renders it to `shortcuts.lua` beside it, a data-only `return { keys,
modifiers, added }` that hypr/shortcuts.lua reads with `loadfile(path, "t", {})`. It is never
`source()`d (Hyprland would reload on every save) and lives outside `~/.config/hypr` (setup.sh's
"hypr files changed" reload never fires on it). The stowed bindings files are never written.

- Ids: every described default bind and gesture carries `id = "area.action"` (a family member
  `family/member`, member = what is printed on the key, so `workspace.go/1` survives a
  numbering change). An id keys the user's changes, so once shipped it is never renamed. Kept:
  `shell.apply-updates`, `shell.power-menu`, `media.sleep` and every `dictation.*` (listed, not
  editable, their combos refused). Dictation is refused because mars-dictate binds and
  `hl.unbind`s Escape and the Copilot key's modifiers + Escape by text, and the Copilot key's
  trigger (with any modifiers: `j/binds` JSON has no `ignore_mods`) is its hold key; a user-set
  dictation key belongs to its own setting. The Copilot key's refusals hold only while
  `dictation.hold` is bound (copilot-key.lua binds it from the key record, and forgets it while
  the key is Right Ctrl, Super or Super+Shift): its trigger with any modifiers, bare Escape, and `mars_copilot_key.escape` (the
  key's modifiers + Escape, none for a key that can't hold), read by `repl` at each judgement.
  Nothing is cached: `j/binds` and that `repl` are read on every ask, and Settings asks
  `hypr.bindings` each time the Shortcuts page opens, so a rerun of copilot-key.lua needs no
  republish. The list of kept ids lives in the Lua only; core reads it from the groups file's
  KEPT field. The refusals that aren't ids (Ctrl+Alt+F1-F12, the Copilot key and its Escapes,
  the layout switch key) stay in shortcuts/rules.rs.
- Not `hl.unbind`: it removes every bind on a key string in every submap, other modules' too.
  The Lua wrapper keeps each id's bind handles and `:remove()`s exactly those, then binds the
  id's effective combos. `hl.bind` with a known id defines it again (`mars_bind_workspace_keys`
  re-runs this way).
- Groups file: `j/binds` has no room for a group and `eval` answers only `ok`, so core asks
  `mars_write_binding_groups(PATH)` to write a file in the runtime dir, reads it and deletes it.
  One line per effective combo, in declaration order (the page's order), an id with none gets one
  line with empty KEYS: `KEYS GROUP DEMO DESCRIPTION ID STATE DEFAULTS FAMILY KEPT` (tabs). STATE
  is `default changed off added taken` (taken: user combos hold all its defaults), DEFAULTS the
  canonical default combos joined by spaces, FAMILY the family id or empty, KEPT `kept` or empty. Described binds
  without an id keep `KEYS GROUP DEMO` and come after, in `j/binds` order; gestures without one
  `MODS+gesture:FINGERS:DIRECTION GROUP DEMO DESCRIPTION`. A line with an unknown STATE is dropped.
  KEYS is the canonical combo both sides use: SUPER CTRL ALT SHIFT, `+`, the key lowercase.
  key_combo.rs holds the one modifier table (bit, config name, cap) and the one `MODS+key`
  parser (`Combo`); everything in hypr/ that reads or writes a combo goes through them.
- `hypr.bindings` (reading, works observing) answers `{groups, set_aside}`; a binding has
  `description combos demo` as before plus `id keys defaults state editable family
  family_modifiers taken_by added`. A family (`workspace.go`, `focus.move`) is one row whose `id`
  is the family id; families change held modifiers only, never one member (no per-member
  override is ever written). Id-less described binds still fold by description stem. Listed:
  described binds, mouse ones too, not release, submap or `switch:` ones.
- `hypr.shortcut_name {id?, modifiers, keycode}` (reading, works observing; no `id` = a new
  added shortcut) names a recorded key and judges it. `hypr.shortcut_set`, `_add`, `_remove`
  and `_reset` are acting (`--allow hypr`; arguments are checked before that). Shapes:
  core/INTERFACE.md 3.2.
- Clashes compare physical keys, not strings: Hyprland matches keysym binds against a
  modifier-free xkb state of layout 0, so `j/binds`' `SUPER+slash` and a recorded `SUPER+code:61`
  are one key. shortcuts/keymap.rs builds that keymap from the five `input:kb_*` options (`getoption`
  answers `[[EMPTY]]` for one never set, read as no name) per
  request (`xkbcommon`, not Send: built, used and dropped with no await between) and resolves both
  sides to keycodes. The ui sends `{modifiers, keycode}` (Qt's `nativeScanCode`); a QML key
  event has no keysym, and Qt's would be the active layout's anyway. Core writes a combo in the
  spelling a default on that key already uses (the Lua "a default combo another id took" rule
  compares strings), else the keymap's name (`code:10`-`code:19` for the digit row).
- Rules (shortcuts/rules.rs) in order: kept (keys of shortcuts marked kept, Ctrl+Alt+F1-F12, dictation, the
  layout switch key) → only F-keys, Print, Pause, Scroll_Lock and XF86 keys may go bare or with
  Shift alone, any other needs Super or two of Ctrl/Alt/Shift → used by another shortcut (a
  family checks every member; a combo the shortcut already holds is its own) → free. A refusal
  is one sentence ("Super+Q is used by Close window.").
- Edits run one at a time in one owner task (shortcuts/task.rs): read the TOML → registry
  (groups file + `j/binds`) → keymap → rules → change → respell every stored combo → write
  TOML, then Lua (`written_if_changed`) → `eval mars_apply_shortcuts()` (1 s) → registry again
  → reply. Respelling gives each user combo the spelling a default on that key uses now (else
  the keymap's name): the Lua decides who holds a combo by comparing strings, core by (modifiers,
  keycode), and a default respelled by an update would otherwise leave one key bound twice.
  Hyprland's answer `ok` is applied; `Shortcuts: …` is applied with that problem (`problem` in
  the reply); "attempt to call a nil value" naming `mars_apply_shortcuts` is a config from before
  this feature, not reloaded yet: no error, the files apply at the next reload. Anything else,
  a timeout or an unreachable socket too, is `failed` ("Hyprland: no answer within 1 s") with
  the files already written; the page words it as saved but not applied yet.
- Unknown ids in the TOML are never pruned: a bindings file that failed to load registers none
  of its ids, and pruning then would lose those overrides for good. Reset all empties `keys` and
  `modifiers` and keeps added shortcuts.
- The TOML is the truth and the Lua always follows it. A TOML that doesn't parse, has the wrong
  shape or is past the limits is set aside in one step wherever it is found (start,
  `hypr.bindings`, an edit): renamed `shortcuts.toml.broken` (overwriting an older one, as
  arrangement does), the empty set rendered over the Lua, `mars_apply_shortcuts()` eval'd (its
  answers as below, but only logged), and the next successful reply carries `set_aside: true`,
  once. After it Hyprland, the files and the page all say defaults, no added rows; an edit sets
  aside first and then works on the empty set, so a refused edit leaves that state too. The
  `.broken` file keeps the old choices. At module start: a TOML that parsed is respelled (when
  Hyprland answers; skipped silently when it doesn't), rendered, written if different and
  applied (an unchanged Lua is not applied again). No TOML but a rendered Lua: the empty set is
  rendered over it and applied, so a later edit can't silently drop changes the page never
  showed. Neither file: nothing is written. The start steps and setting aside are acting: a dev
  core reads the user's files but never renames, writes or evals; it answers a broken file as
  the empty set with `set_aside: true` in every reply while the file stays broken.
- Limits (shortcuts/limits.rs) must equal what hypr/.config/hypr/shortcuts.lua checks when it
  reads the file, since past any of them the Lua drops every change: ids `[A-Za-z0-9._/-]` up to
  100 bytes, a combo up to 100 bytes of `[A-Za-z0-9_:+]` with one key that is no modifier word,
  32 combos a list, modifiers up to 40 bytes, 200 added, a name 1-200 bytes, a run line 1-4096
  bytes (`mars-app ` and the id counted), added ids unique. Core is stricter where it writes
  only one form (no spaces, only SUPER CTRL ALT SHIFT). They are checked where data enters
  (`Mine::parsed`, the verbs' arguments) and once more before an edit is written.
- Added shortcuts (`mine.N`, group "Your shortcuts") open an app (`run = "mars-app ID"`, ID
  `[A-Za-z0-9._-]`, not starting with `-`, because it goes through a shell) or run a command.
  N comes from `last_added` in the TOML and is never given twice, so a dialog still holding a
  removed id can't edit a newer shortcut; past u32::MAX (only by hand edits) an add is refused.
- Not in v1: gestures and mouse drags are listed, not editable; a family can't be turned off or
  changed per member; a later bind without an id on a user's combo is not caught at apply time.
- Key names (`KeyCombo`, shared with the launcher): modmask bits 64 SUPER, 4 CTRL, 8 ALT,
  1 SHIFT; X keycodes 10-19 are the digit row by position (10 is 1, 19 is 0), 20 `-`, 21 `=`;
  XF86 keys not in the name table split into words at capitals and digits. A labelled key that
  sends modifiers with it is shown as its label without them: the Copilot key reaches Hyprland as
  Super+Shift+code:201 (F23, which xkb names XF86TouchpadOff); the label is fixed to that
  sequence, so a key record with another one shows its keys by name (KeyCombo has no record); touchpad keys sent as a chord as
  Ctrl+Super+XF86TouchpadToggle or Ctrl+Super+F24 (the firmware holds Ctrl+Super).

## Sockets

- `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE`, or none outside Hyprland.
- Queries (`j/workspaces`, `j/monitors`, `j/activewindow`) go on `.socket.sock`, one connection
  per request, as hyprctl does. Events are the lines of `.socket2.sock`. Several readers are
  allowed, so a dev core reads beside the live shell.
- `hypr.plugins` (plugins.rs) is every loaded Hyprland plugin by the name Hyprland lists, each with
  what its `status()` says (`src/hypr/plugins/shared/mars_hypr/status.hpp`; `{}` for a plugin
  without one, which is most). One `repl` call reads them all, through `hl.get_loaded_plugins()`,
  at each connect, on each `configreloaded` (Hyprland reloads its config after every plugin load
  and unload, `PluginSystem.cpp`) and on each `marsstatus>>NAME` line, which a plugin posts when a
  status field changes. Lines start with `plugin `, so an error answer is never taken for a list.
  It is `{}` while Hyprland can't be reached, and when the first read fails, so windows, which
  publishes nothing before its first value, never stays silent.
- `drag` (drag.rs) comes from the `mars-drag` plugin (`src/hypr/plugins/mars-drag`): `marsdrag>>start,<mimes>`,
  `marsdrag>>move,<x>,<y>` (layout logical px, ~60 Hz, only during a drag; the shelf measures
  proximity from it instead of an input zone that swallowed drops) and
  `marsdrag>>end,dropped|cancelled` on `.socket2.sock`. The plugin sends only the offered
  mime types, never the data, so "files" means a `text/uri-list` without `text/x-moz-url` (file
  managers), "url" means `text/x-moz-url` (browsers' links and pictures); `link.send` still
  checks each URL's scheme. The end keeps what the start offered (`image` is read by `link.send`
  when the drop arrives, which may be after the end), and a start and end in the same batch of
  lines are both applied.
- `hypr.pinch` (pinch.rs) comes from the `mars-pinch` plugin (`src/hypr/plugins/mars-pinch`):
  `marspinch>>begin,<serial>,<monitor>` (a pinch in), `marspinch>>spread,<serial>,<monitor>`
  (a spread with the overview open) and `marspinch>>end,<serial>`. Only the start and the lift
  come as lines; the gesture itself is in the plugin's shared memory, which the ui reads per
  frame. A begin and end in one batch still publish the new serial with `down: false`, so the
  ui acts on a new serial whatever `down` says. An end of another serial is not heard.
- `hypr.swipe` (swipe.rs) comes from the `mars-swipe` plugin, which looks at Hyprland's swipe
  each frame it draws: `marsswipe>>move,<session>,<monitor>,<from>,<to>,<shift>` while the page
  is moved and `marsswipe>>end,<monitor>` the first frame it no longer is, however the swipe
  stopped (landed, cancelled, a config reload, a touch swipe too). The page is what the shell
  follows, not the fingers: the plugin stretches it past a neighbour and makes the fingers unwind
  that before it moves back, which a replay of Hyprland's own rules could not see. The
  direction is the shift's sign, not `to - from`: a workspace not made yet has no number until
  Hyprland lands it, and with `workspace_swipe_use_r` off the next one along can wrap.
- `hypr.rise` (rise.rs) and `hypr.touchpad` come from the same plugin, because it is inside
  Hyprland, which has the touchpad open already: core itself needs no access to `/dev/input` for
  them, and the plugin knows the held modifiers. `marsrise>>move,<serial>,<fingers>,<super>,<mm>`
  per touchpad frame, then `marsrise>>end,<serial>,<fingers>,<super>,<mm>,<mm/s>`; only moves of one
  serial replace each other, so an end is never dropped for a later line. What a rise does (the
  overview, a screenshot, the lock) is the ui's. `marstouch>>down` is published before anything
  Hyprland is asked, because the boost it starts is worth the first milliseconds only.
- Swipe lines keep socket order against the workspace rows: moves of a batch go out before its
  queries, its `end` and anything after it once the rows are published (Hyprland's workspace
  events come before the `end`). Moves of one session in a batch keep only the last.
- A blocking query exists for threads of their own: the touchpad reader asks Hyprland's options
  and workspaces as a swipe begins. Other modules use the
  async one (the launcher's windows and bindings).

## Events

- The lines that arrived together cause one query each. When the event socket closes (Hyprland restarting) it tries
  again every 2 s.
- The bar reads the workspaces again after workspace and window events, plus
  `configreloaded` (a scale or monitor rule may have changed). The active window is read again
  after its own list of events (focus, fullscreen, title, window open and close, workspace and
  monitor focus).
- A read with no answer (each query gets 500 ms; Hyprland busy at login, or a slow machine
  starting every module at once) is read again every second until one answers, so the bar never
  waits for the next event to show the workspaces. The loaded plugins' list is read again the
  same way, so a reload that keeps Hyprland busy never leaves Settings thinking a plugin is missing.

- `openwindow` and `hyprskeleton>>reserved`, `claimed`, `released` and `cancelled` lines are
  told to the `launch` module as commands, in the order they came, before the queries that follow
  them (`reserved` as `launch.card_shown`). `cancelled` changes no slot: the `released` before it
  does.
- A reserved slot (the plugin's `hyprskeleton>>reserved,TOKEN,X,Y,W,H,tiled|floating`) is a
  window to Hyprland's counts but not to ours: `slots.rs` remembers the focused monitor's active
  workspace when a `tiled` line comes (the event carries none) and forgets it at `claimed` or
  `released`; those lines force a workspaces re-read, and `hypr.workspaces` and so the bar are
  published with the slots taken off `windows`. A `floating` card is no layout slot and is not
  counted; a line without the word is `tiled`. `moved` is not
  heard: a workspace id does not change with its monitor. A window that beats a card's show
  delay comes as `claimed` + `released` with no `reserved` before them: nothing was remembered,
  so nothing is taken off.

## Topics

- `hypr.workspaces {id: s(num), num, name, monitor, windows}` in id order. A workspace without
  an id (a special one can come so) is skipped, as the bar does.
- `hypr.monitors {id: connector, focused, x, y, width, height, transform, scale, logical_width,
  logical_height, active_ws}` in Hyprland's order. `width`/`height` are the pixel mode;
  `logical_*` the layout size. `monitor.rs` is the one place a monitor's logical size is worked
  out (pixels / scale, rounded as Hyprland rounds, swapped when the transform is odd: 1, 3 and
  the flipped 5, 7 turn it sideways; scale floored at 0.25, so a 0 never divides). The overview,
  emoji picker, lens, swipe gesture and arrangement all read monitors through it.
- `hypr.active {window: address?, class, title, fullscreen, pid?, opaque}`; Hyprland answers `{}`
  for none. `opaque` is the window's `opaque` prop (`getprop`, false with no window). Setting a
  prop sends no event, so SUPER+Backspace sends `custom>>mars-opaque` (`hl.dsp.event`) after its
  toggle and that line reads the active window again. Shell app windows draw their own glass and
  follow it (ui `AppWindow`, docs/adr/0005).
- `hypr.clients`, Hyprland's clients one row each (id = address), queried only while someone
  follows it (the claude extension does): once when followed, then 250 ms after the first event
  that reads layout or the active window (a burst or a retitling terminal costs one read), and
  again a second after a failed read.
- `hypr.bar/CONNECTOR`, computed from the same two queries while some bar follows it: the slots
  the bar on that monitor shows: its own workspaces above 0,
  the persistent 1-5 unless another monitor has them, and its active one, in number order.
  `empty` (no windows) is drawn quiet, `active` carries the pill. Labels follow the `bar`
  topic's numbering (followed through the hub, read again at each publish; none yet is
  `from_zero` with the book): from 0, workspace 1 is workspace 0 (its icon) and 2-10 count from
  1; from 1, 1-10 are their numbers. Any other is a dot. `rows::label` and `rows::key` are the
  one place a number becomes what the bar, the overview and its keys show; the SUPER binds
  (hypr/bindings/tiling.lua, `mars_bind_workspace_keys`) make the same map in Lua. The topic is None when Hyprland has no such monitor
  (the bar isn't there; the topic is left as it was). Goldens: `core/goldens/bar.jsonl`.
- Until the first queries answer, the topics stay not ready.
- Hyprland's request socket queues 10 connections and refuses the rest at once (EAGAIN), so
  `socket.rs` opens at most 4 at a time for the whole core; waiting for a turn counts toward the
  question's time limit. Several questions of one reader go in one `query_each`.
