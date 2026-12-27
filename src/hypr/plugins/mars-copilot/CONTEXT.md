# mars-copilot: context for agents

What it does for people: `README.md`. This file is how it works, for changing it.
Hyprland 0.57.2; source for reading in `~/.cache/mars/hyprland-src`, headers in
`/usr/include/hyprland/src`. Repo rules: root `AGENTS.md` ("Built things"). Words: the Keys
section of `src/hypr/GLOSSARY.md` (Copilot key, key record, hold back, one-shot).

## Files

| File | Owns |
|---|---|
| `common.hpp` | includes, `PHANDLE`, `g_broken`, `guarded()` |
| `sequence.hpp/.cpp` | `CSequence`: key events in, `SStep`s out (the event goes on, or a key is delivered; an event no step names is swallowed). Std only |
| `keys.hpp/.cpp` | the two hooks, `deliver`, the hold-back timer and mouse listener, hooking in and out |
| `api.hpp/.cpp` | `hl.plugin.mars_copilot.set{...}` and `status()` |
| `main.cpp` | `PLUGIN_*`, `disableAfterError` |
| `test/sequence_test.cpp` | `make test`: each choice on a holding and a non-holding key, flushes, one-shots, stop |
| `rig/` | `make rig-test`: `fake_keyboard.cpp` (a test plugin: an `Aquamarine::IKeyboard` named `mars-copilot-test` given to `CInputManager::newKeyboard`, keys sent from Lua, a log of what Hyprland went on with), `run` (cases through `../shared/rig`) and `key-watch` (how a machine without a key record learns the key: the real Lua files, `key-watch.lua` their config) |

Lua side: `hypr/.config/hypr/copilot-key.lua` reads the key record and the choice and calls
`set`; `bindings/dictate.lua` binds dictation to the sequence only while the choice is dictation.
The record (`$XDG_STATE_HOME/mars/copilot-key.json`, the installer's) also carries `default`,
what the key is for while Settings has no choice: the installer decides whether dictation can run
there, so neither the Lua nor this plugin reads memory or CPU flags.

## The key path in 0.57.2 (what the hooks rest on)

1. `CKeyboard`'s listener on the Aquamarine keyboard's `key` (`src/devices/Keyboard.cpp` ~31-42):
   `updatePressed(key, pressed)` (its own `m_pressed`, which `shareKeyFromAllKBs` reads), then
   `m_keyboardEvents.key.emit`, then, only if `updatePressed` changed something,
   `updateXkbStateWithKey(key + 8, pressed)`.
2. `m_keyboardEvents.key` has one listener, `CInputManager::setupKeyboard`'s, which calls
   `CInputManager::onKeyboardKey(event, keyboard)` (`InputManager.cpp` ~1701): the enabled check,
   the `input.keyboard.key` bus event (cancellable, but it doesn't carry the keyboard), input
   capture, `Hotkeys`/`Keybinds::onKeyEvent` (binds), the seat's keyboard handlers, then
   `shareKeyFromAllKBs`, then the input method or the seat (`sendKeyboardKey`).
3. `IKeyboard::updateXkbStateWithKey` (`IKeyboard.cpp` ~434) updates xkb and, when the modifiers
   changed, emits `m_keyboardEvents.modifiers`: `onKeyboardMod` sends them to the input method or
   the seat.

So cancelling the bus event alone would still change the modifiers. The plugin hooks
`CInputManager::onKeyboardKey` (it has the keyboard; not calling the original hides the key from
binds, apps and the input method) and `IKeyboard::updateXkbStateWithKey` (skips exactly the call
that follows a swallowed key: `g_skip` names that keyboard, xkb key and direction and is cleared
at every key and at the next xkb call). A delivered key is step 2's original then step 3's
original through the trampolines (`deliver`), which is all `CKeyboard` does after
`updatePressed`. In the 0.57.2 binary both are exported and called, never inlined
(`objdump -d /usr/bin/Hyprland`: two direct calls of `onKeyboardKey`, one tail jump to
`updateXkbStateWithKey`), so every key goes through the patched entries.

The recorded keyboard's `m_pressed` is kept as what went on, not what arrived, because
`shareKeyFromAllKBs` reads it: a code any keyboard has there stays down at the seat. `updatePressed`
runs before the hook, so a swallowed key is put back (`SPressed::set`: down only if `holdsDown`), and
`deliver` notes each key it delivers. A held-back key let go before the window runs out had no
`m_pressed` to change, so `CKeyboard` leaves its xkb update out: the hook then notes the release and
does that update itself (`LEFT_OUT`), or the key stays down. Without that a Super release the firmware never sends would
keep Super down at the seat, and another keyboard's Super let go while the Copilot key is down would
wait for ours. `updatePressed` is protected and exported; `SPressed` is a derived type that names it.

## The sequence (`sequence.cpp`)

- Matching (`place`): the recorded keyboard's presses must come as `press` in order, each within the
  window (`windowMs(burst_ms)` = max(2 × burst, 8) ms, by the events' own times) of the one before. A
  key of it that is down already (`m_arrived`) counts as come: the kernel sends no second press.
  A prefix key in the target (`passesAtOnce`) goes on at once; any other is held back. Anything
  else, from any keyboard, a release, the timer or a mouse button flushes the held keys in order
  (`flush`). The trigger completes it (`triggered`): held keys and the trigger owe a swallowed
  release (`m_swallowUp`), target keys that aren't down yet go down (`m_down`). A target key of the
  sequence that went on already joins `m_down` too and owes a swallowed release, so the target is let
  go in one place whatever releases the firmware sends.
- Holding key (`HELD`): the trigger's release lets go of `m_down` (`endsHold`), or, should it never
  come, the last release of the others (so the hand letting go of
  both Left Shift and Left Super while the key is down ends it early). Not the first release: see "Shift with a key that holds".
- A target key the hand presses as well, and the sequence doesn't have (Ctrl_R), is left to the
  hand's own release when `m_down` is let go.
- Non-holding key (`ONE_SHOT`): every release of the burst is swallowed (a modifier the hand held
  first joins `m_down`: the firmware lets go of that one too, at once), and `m_down` is let go after the release of the first non-modifier
  key pressed from then on, on any keyboard (`afterPassed`), or after a mouse button pressed
  during it is let go (`mouseButton`, then `afterMouseButton` once Hyprland has handled the
  release, so the app sees the click with the modifier), or `ONE_SHOT_MS` (5 s) after the last
  key or button (`timeout`; never while that key or button is down). During a one-shot every key of the
  sequence is held back (the target may hold it down already); a second whole sequence only lets
  go (a second tap takes it back). A held key flushed while the target holds the same code down
  is not delivered twice: it joins the swallowed releases.
- A press of a key that still owes a swallowed release clears that debt (its release was lost,
  a VT switch).
- `stop` (another `set`, `act = "none"`, unload, an error, the keyboard gone): flush and let go.
  The debts stay for `takeOwed`: another setup for the same keyboard takes them over (`owe`), so
  the firmware's releases after a change mid-press still reach no bind. Anywhere else (the setup
  goes to `none`, another device, unload) they are dropped: the firmware's later releases go on as
  plain releases and can reach a release bind. Keeping them would mean a hook while idle.
- `wait()` says when `timeout` is due (the window while holding back, `ONE_SHOT_MS` during a
  one-shot, else never) and `wantsMouse()` whether buttons matter; the plugin arms the timer and
  keeps the mouse listener by them after every event.

## Shift with a key that holds

From the kernel's and libinput's source and key logs people posted of their laptops, not measured
on a machine of ours:

- Copilot key held, then Left Shift: the kernel has 42 down from the firmware, so the hand's press is
  a repeat (`value` 2, atkbd's `test_bit`), which libinput drops (`fallback_process_key`), or a press the
  input core drops. `EVIOCGKEY` says 42 is down either way. Nothing here can tell, so Settings says
  to press Shift first or use Right Shift. Pressed a second time it does arrive, and goes on.
- The hand's release of it does arrive (42 up), and some firmware (seen on an ASUS) then sends only the
  trigger's release for the key: Super's never comes. So the first release must not end the hold, and
  Super can't be left to its own release. The kernel still has 125 down after that: the next Copilot
  press arrives without it (`place` allows it), and the hand's next Left Super press is lost.
- Left Shift held first: the firmware's Shift release comes with the key's, also while the hand is still
  on Shift, and that firmware sends no second one when the hand lets go. So Shift is let go with the
  key: a lost Shift is better than a stuck one.
- Firmware that sends the sequence's releases just before any other key's press (seen on an HP) can't
  be combined with a key while held, whatever the choice. Its log has 54 ms inside the sequence, more
  than `key-watch.lua` takes for one press, so Settings makes no key record there and says that the
  key can't be changed.
- A burst split by a stall or a click goes on as the hand's Super and Shift, and its trigger still
  counts. With Right Ctrl on that ASUS, Left Shift let go during such a hold can leave Super down
  until its next release: nothing tells the firmware's Super from the hand's there.
- "Swap Alt and Super" on the built-in keyboard swaps this Super too: xkb reads 125 as Alt.

## Hooks in and out

`createHooks` finds both (`mars_hypr::createHook`), hooks once and unhooks, so a Hyprland they
can't be hooked in fails the load. `rewrite` with a setup hooks in (and makes the timer) when not
in; with none, it stops the sequence while still hooked (its keys go through the trampolines),
then unhooks. The same setup again changes nothing, so a config reload doesn't let go of a held
key. While unhooked, `passKey`/`passXkb` call Hyprland's functions directly; a hook removed from
inside a hook (`disableAfterError`) is safe because the trampolines are never unmapped
(`CFunctionHook::unhook`) and nothing calls `m_original` after it is null.

## Later, not now

The timer, a button release and the recorded keyboard's destroy only set a flag (`SLater`) and
arm a second timer at 0 ms (`g_laterTimer`, `onLater`). `updateTimeout` only schedules the
timerfd update as an idle callback (`scheduleRecalc`), which libwayland runs after every source
ready in the same `epoll_wait`, so the timerfd is ready at the next `epoll_wait` at the earliest.
`g_laterTimer` is added before the hold-back timer, so the timer pass that fires the timeout has
already gone by it. Events that arrive by the next `epoll_wait` may come before or after it; only
what was ready with the event that asked for it is sure to come first. So:
- a hold-back timeout after a stalled loop comes after the keys libinput already had, and the
  events' own times decide; a key that re-armed the timer meanwhile cancels it;
- a one-shot ended by a click lets go after Hyprland has sent the button release to the app;
- a destroyed keyboard's held keys are let go once `destroyKeyboard` has given the seat another
  keyboard: releases only, through the seat's keyboard (`g_pSeatManager->m_keyboard`) if it is
  enabled and allowed (else `onKeyboardKey` would drop them), never through the dying one. If a
  keyboard is watched before that (one of the same name re-created at once), the old one's keys
  are let go first, in `watchKeyboard`, so the flag can't land on the new one;
- the mouse listener is reset from `sync()` there or at a key, never from inside its own call.

Both timers are removed with the hooks, and `onTimerFire` never calls a removed one (it checks
the strong count), so no callback outlives the plugin.
