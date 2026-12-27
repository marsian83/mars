# mars-copilot

The Copilot key as Right Ctrl, Super or Super+Shift, for Settings' `[input] copilot_key`. The key isn't
a key of its own: its firmware sends a fixed sequence, modifiers then a trigger (Super+Shift+F23
on most laptops), and either holds it while the key is down or sends the press and the release
at once. This plugin turns that sequence, on that keyboard only, into the chosen keys:

- **Right Ctrl, on a key that holds.** Ctrl_R goes down with the key and comes up with it, at the
  trigger's release; the rest of the sequence is swallowed.
- **Super, on a key that holds.** The firmware's own Super goes on at once; its Shift and the
  trigger are swallowed.
- **Super+Shift, on a key that holds.** The firmware's own Super and Shift go on at once; only the
  trigger's press is hidden, so there is no delay at all. Both are let go at the trigger's release.
- **On a key that doesn't hold**, any target is a one-shot: down from the tap until the next
  non-modifier key (on any keyboard) or mouse button is let go, so a tap then C is Ctrl+C and a
  tap then a click is a Ctrl-click. A second tap takes it back; 5 s with no key and no button
  lets it go.

A key of the sequence that the hand holds already (Left Shift, then the Copilot key) counts as
come, so Shift first and then the key is Shift with the target. The other way round only Right Shift
works on a key that holds: while it is down its firmware has Left Shift down, and the hand's press of it never
leaves the kernel.

Holding back, not taking back: a key of the sequence the target doesn't keep (Super and Shift for
Right Ctrl, Shift for Super) is held back for `max(2 × burst_ms, 8)` ms. The trigger following drops it; anything
else first (another key, any release, the window running out, a mouse button) sends it on, in
order, with its own time. A key that went on is never taken back. The window running out is
acted on only after the event loop has handled everything ready with it, so a stalled loop
doesn't split the burst.

While the key is Dictation's (or there is no key record) the plugin has no hook in: Hyprland's
key path is its own, at no cost.

## Lua

Set by `hypr/.config/hypr/copilot-key.lua` at every load and when it runs again, from the key
record (`$XDG_STATE_HOME/mars/copilot-key.json`, written by the installer: device, `press`,
`holds`, `burst_ms`, and `default`, what the key is for until Settings says otherwise) and the
choice (`[input] copilot_key`):

```lua
hl.plugin.mars_copilot.set({ device = "at-translated-set-2-keyboard", press = { 125, 42, 193 },
    holds = true, burst_ms = 3, act = "right_ctrl" })   -- or "super", "super_shift"
hl.plugin.mars_copilot.set({ act = "none" })             -- stop: hooks out
hl.plugin.mars_copilot.status()                          -- { rewriting = true }
```

`set` answers `true`, or `false, why` for a table it can't use. It hooks in or out at once; a
change lets go of whatever the old setup held down first, and the new one still swallows the
releases the old one owed. `status().rewriting` is whether the hooks
are in; the plugin posts `marsstatus>>mars-copilot` when that changes.

## What it touches

- Hooks, only while rewriting: `CInputManager::onKeyboardKey` and
  `IKeyboard::updateXkbStateWithKey` (found and hooked once at load, so a Hyprland they can't
  be hooked in fails the load).
- While a key is held back or a one-shot is down: one `CEventLoopTimer` armed, one
  `input.mouse.button` listener, and a 0 ms timer that handles the timeout and button releases
  after the current batch of events.
- A destroy listener on the recorded keyboard: if it goes while holding keys down, they are let
  go through another keyboard.
- Keys it delivers go through Hyprland's own `onKeyboardKey` and xkb update for the recorded
  keyboard, so binds, apps, input methods and the modifiers see ordinary keys.
- Unloading it sends on what it holds back and lets go of what it holds down.

Repo files: this folder and `hypr/.config/hypr/copilot-key.lua`, which loads it only where a key
record exists and the key is set to Right Ctrl, Super or Super+Shift, then tells it what to do. A machine
without the key, or with it on Dictation, never loads it.

## Build, test, remove

```sh
make install     # $(PREFIX)/lib/mars/plugins/mars-copilot.so (PREFIX /usr unless given); mars-hypr-plugins does this on setup
make test        # the sequence, without Hyprland (test/sequence_test.cpp)
make rig-test    # a private headless Hyprland and a scripted keyboard (rig/run, rig/key-watch)
```

To remove: unload it and delete this folder. `copilot-key.lua` finds no `mars-copilot.so` and
leaves the key on Dictation's binds.
