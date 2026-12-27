# input

Settings > Keyboard & Mouse (core/INTERFACE.md 3.1i2). Facts the code can't show:

- The topic is what Hyprland has (`getoption`), not what settings.toml says: input.lua decides
  the defaults and the system's keyboard when `[input]` has no layout, and reading it back from
  Hyprland keeps that in one place. So a change is written, then the Lua file of each part it
  touches is run again (`mars_run_again` in hyprland.lua, through `socket::config_file_runs_again`), then the topic is asked
  again.
- Three parts: hypr/input.lua the keymap (kb_*, Num Lock at login, the swaps), hypr/input-feel.lua key repeat, the pointer
  and the touchpad, hypr/copilot-key.lua the Copilot key. Setting
  the keymap again resets the active layout, and Hyprland also does so when the key repeat changes,
  so after every `input.set` the layout in use is put back (`Since::KeymapSetAgain`). A change runs
  every part it touches, and a failure in one still runs the rest (the first failure is the
  answer). Each file is run again whole, so it
  holds only `hl.config` and `hl.device` calls and plain values; a window rule there would be added once more on
  each change (the per-app scroll speeds live in windows.lua for that reason).
- `runner.rs` is the module's loop, `state.rs` the topic, `applying.rs` `input.set`, `hotplug.rs`
  the device watch. A dev core never switches layouts, watches keys or writes.
- input-feel.lua's starting pointer and scroll speeds are its global `mars_input_defaults`,
  published as `sensitivity_default`/`scroll_speed_default` (Lua `repl`), so Settings measures a
  speed from the one place that sets it.
- Hyprland is asked for the topic only while someone follows it (the page is open): at follow,
  after an `input.set`, after a config load and when a device comes or goes. Unfollowed, a config
  load costs nothing here.
- The options are asked in one batch (`socket::query_each`), so a page's state
  is one reading. When the batch fails, the last published state stays: publishing nulls over it
  would take the Touchpad rows off the page. Only a topic never read yet is published as nulls.
- `kb_options` is written whole from Hyprland's current list: with no `kb_options` chosen,
  input.lua uses the system's options (minus `terminate:`), and those must survive a Caps Lock
  pick. A `grp:` option of the system's own (kbd-model-map gives two-layout rows one) is kept
  until another switch key is picked.
- The switch keys offered avoid the shell's bindings: Super+Space opens the launcher, so the
  first pick for a second layout is Alt+Space. xkb toggles on the key combination itself, so
  Alt+Shift also fires inside Alt+Shift+Tab, and Ctrl+Shift inside every Ctrl+Shift shortcut.
- xkb takes at most 4 groups, hence at most 4 layouts.
- The layout names and the catalog come from base.lst (xkeyboard-config, a dependency of
  libxkbcommon); nothing is kept. Publishing names only the layouts in use, in one pass with no
  sort, and `input.set` checks asked layouts the same way; only `input.layouts` builds and sorts
  the whole catalog.
- `input:sensitivity` moves every pointer, so input-feel.lua sets the mouse's globally and gives
  each touchpad its own with `hl.device`, by name (touchpad-feel.lua, the only file run again when a
  touchpad arrives: all of input-feel.lua would undo user.lua). A config is read before Hyprland has opened any
  device, so touchpads.lua takes the names from the kernel's list. `hl.device` holds until a full
  reload and an unknown name does nothing. One speed moved both before: the first mouse speed
  picked on a machine with a touchpad writes the speed in use as `touchpad_sensitivity`, so the
  touchpad doesn't change under the hand.
- What is attached (`devices.rs`) is the kernel's `/proc/bus/input/devices`, not `hyprctl devices`:
  that has no bus, no key bits and no "is a touchpad". Left out: virtual devices, the mouse a
  touchpad also shows up as, and the PS/2 mouse port laptops keep with nothing in it. An i2c or
  PS/2 keyboard is built in, a Bluetooth one is not, and for USB udev's `ID_INTEGRATION` says.
  The kernel tells nobody that file changed, so `dev/input` is watched and read `SETTLE` later
  (one keyboard brings several devices, and udev writes its record after the node).
- A built-in keyboard claims a number pad whether it has one or not, and a Copilot key is no key
  of its own, so both show only once pressed. While the topic is followed key-watch.lua runs in
  Hyprland and tells of those two keys alone (`custom>>mars-key ...`, passed on by the hypr module
  as `input.key_shown`); nothing else typed leaves Hyprland. A config reload drops the watch, so
  it is started again then. A number pad pressed on a built-in keyboard is remembered
  (`number_pad`); a Copilot key without a record gets one. The
  firmware sends Super, Shift and F23 within 30 ms. Up to 120 ms is slow firmware (an HP takes 54):
  no record, and `copilot_watch` says "too_slow". Super or Shift held for longer is a hand, and tells
  nothing: the kernel drops the firmware's own press of a key that is already down, so a record made
  then would lack it. Ctrl and Alt are no part of the key and are left out.
- The dictation bind lets a press go to Settings instead only while `input.copilot_press` is followed
  (`mars_settings_asks_for_copilot_key`, told again with every new watch). The page that asks for the
  press follows it, so the key dictates as always in every other place, Settings' other pages too.
- A Copilot key is also learned with nobody following the topic: without a record the dictation bind
  has key-watch.lua listen for the next press (`run with "next"`, ten minutes at most). Core only
  gets the same event, and writes a record only when there is none.
- Hyprland switches layouts on the keyboard that was pressed only. `shared_layout.rs` keeps the
  others on the same one: on `activelayout` (the hypr module's `input.layout_switched`) and when a
  keyboard arrives. A switch by hand is one keyboard's index differing from the last one seen on
  that same keyboard (by its address, a replug is a new one). `switchxkblayout` also makes that
  keyboard the one apps hear, with its keymap, Caps Lock and Num Lock. So only keyboards that
  type take part (Hyprland lists power buttons and virtual ones too), only with the very same keymap
  (one with Alt and Super swapped keeps a layout of its own), and one whose locks differ waits.
- Alt and Super are swapped with `altwin:swap_lalt_lwin` in that keyboard's own `kb_options`
  (left keys only, the right Alt stays AltGr). `swap_alt_super` holds Hyprland's names, all the
  ones a keyboard goes by, and keeps those of keyboards not connected now.
- The accent key is xkb's `compose:`. The right Alt isn't offered while a layout in use types with
  it (AltGr), and picking such a layout drops it.
- `letters.rs` compiles the layout with libxkbcommon, so the picture in Add a layout is what the
  keys type, not a table of ours.
- The Copilot key: the key record is written by the installer, which presses the key and
  decides the `default` (dictation needs memory and a processor this machine may lack).
  copilot-key.lua reads it and decides everything the topic shows (`mars_copilot_key`, read
  back in one `repl` like the speeds, with mars-copilot's `status().rewriting`: after
  `input.set` the topic is asked at once, before the hypr module may have read the plugin's
  `marsstatus` line). Core's own `CopilotKey` (copilot_key.rs) only says whether a record exists,
  for refusing `input.set` and for the Welcome, and gives its default; it accepts what the Lua's
  pattern reads (a version of 1.x, an unknown default as dictation) so the two never disagree on
  whether there is a key.
- Picking the record's default removes `copilot_key` from settings.toml (`Entry::Absent`), so a
  record written later with another default still applies.
