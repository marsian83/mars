# mars-plymouth

The splash and the disk passphrase screen, as a Plymouth script theme (`mars.plymouth`,
`mars.script`). Both run from the initramfs before the disk is open, so nothing here may read
the user's theme: white on black only, the accent never appears. Words: `GLOSSARY.md`.

## Files

- `mars.plymouth`, `mars.script`: the theme. Installed to `/usr/share/plymouth/themes/mars/`
  together with `1x/` and `2x/`.
- `svg/`: the sources. `mark.svg`, `drive.svg`, `glow.svg` and `caret.svg` are drawn by hand;
  `arc.svg`, `svg/1x/` and `svg/2x/` (dots, words, layout codes) are written by `make-art` from
  the constants at its top, which must match the ones at the top of `mars.script`.
- `make-art`: writes the generated SVGs and renders every SVG to `1x/` and `2x/` with
  rsvg-convert, stored as white plus alpha (grey+alpha PNG). Needs librsvg, Pillow, fontTools
  and the Geist font (`otf-geist`). Run it after changing a source or a string.

Installed size: 88,393 bytes (56,717 of PNG for both scales, 31,430 of script); about 60 KB zstd-compressed.

## The scene

`mars.script` draws the way the mock's canvas did, from one clock: every frame
(`Plymouth.SetRefreshFunction`, 50 a second) sets each sprite's image, place and opacity from
named tweens. Plymouth's script language has no time call, so `Clock.now` advances by one
frame per refresh; a frame that runs late stretches time a little rather than skipping.

- The horizon is one arc image cropped at load into 56 vertical strips. Each strip's opacity
  is the taper times the light's Gaussian, so the light moves without redrawing the arc. The
  field's still horizon and the loader share the strips, combined as two layers of white.
- Dots and grid cells come from a pool of sprites, handed out in order each frame and hidden
  when unused, with radii picked from ten prerendered sizes.
- The mark's 0.94 to 1 settle uses sizes made once at load with `Image.Scale`.
- Plymouth has no exp and no pow: the light's Gaussian is a table built at load, and the few
  exponentials (the sway, the dots' follow) use a series.

Script language traps that shaped the code: a name assigned in a function becomes a global if a
global of that name exists, so every temporary is declared `local.` and all state lives in a
few global hashes declared at the top; number literals need a leading digit (`0.5`, never
`.5`); string escapes are only `\n`, `\e`, `\0` and `\"`, so `TAB_KEY` holds a literal tab.

### Scale

`Window.GetHeight()` of 1440 or more picks `2x/`. Plymouth scales the whole screen by itself on
high-density panels and then reports the smaller logical size, which picks `1x/` drawn
upscaled. For sharp art the system sets `DeviceScale=1` under `[Daemon]` in
`/etc/plymouth/plymouthd.conf`, so the theme sees real pixels and chooses. The grid takes two
rows when the narrowest display is under its row width plus 160 px on each side.

## Plymouth callbacks

| Mock state | Plymouth |
|---|---|
| Splash: mark fades in from 0.15 s, horizon from 1.2 s | script start; refresh |
| Passphrase screen appears | `SetDisplayPasswordFunction(prompt, bullets)` while on the splash |
| Typing, Backspace, clearing | the same callback; `bullets` is the typed length |
| Enter: dots lift, light starts | `SetDisplayNormalFunction` while a prompt was showing and `bullets > 0` |
| Wrong passphrase: sway, "Try again" | a new password prompt with the same text while checking |
| Right passphrase: drive into mark | `SetUpdateStatusFunction("systemd-cryptsetup@….service")`, or `SetRootMountedFunction`, with no prompt showing |
| Tab: recovery key and back | `SetValidateInputFunction(entry, "\t")`, answered false |
| Empty Enter ignored | `SetValidateInputFunction(entry, "\n")`, answered false when `entry` is empty |
| Recovery grid counts letters only | the validate callback's `entry + added`, read for dashes |
| Caps Lock line | `Plymouth.GetCapslockState()`, read every frame |
| Layout code | `Plymouth.GetKeyboardLayout()`, read every frame, mapped by its xkb name |
| Resolve | `SetUpdateStatusFunction("resolve")` |
| Plymouth stops drawing | `SetQuitFunction`: every sprite goes to 0, so a retained frame is black |
| Monitor added or removed | `SetDisplayHotplugFunction`: layout and scale are measured again |
| A boot message (fsck) | `SetMessageFunction` / `SetHideMessageFunction`, in the message line on the splash, only when `Image.Text` works |

`Plymouth.GetMode()` is not read: start-up, shutdown, reboot and updates all show the same
splash, and the passphrase and resolve paths only run when their callbacks come.
`SetKeyboardInputFunction` is not used: the validate callback sees the same keys first and can
refuse them.

## What systemd and Plymouth actually send

Checked against Plymouth's `main` (daemon `plymouthd-interaction.c`, script plugin) and
systemd's `main` (`src/cryptsetup/cryptsetup.c`, `src/shared/ask-password-api.c`,
`src/core/manager.c`).

- **The prompt.** systemd-cryptsetup asks "Please enter passphrase for disk NAME:", "… recovery
  key …" or "… passphrase or recovery key …" (when a recovery key is enrolled). The initramfs's
  `systemd-ask-password-plymouth` agent hands it to Plymouth, which calls the password callback
  with 0 bullets and again after every key.
- **Enter.** Plymouth answers and, with no other prompt queued, calls display normal. Nothing
  says yet whether the passphrase was right.
- **Wrong.** systemd-cryptsetup logs the failure and asks again with the same text, so the
  theme sees a fresh prompt while checking. That is the only wrong-try signal; there is no
  message. A prompt with different text is another disk, not a wrong try. After `tries=`
  attempts (3 by default) it stops asking and the unit fails; set `tries=0` in the crypttab
  options (`rd.luks.options=tries=0`) so the screen never waits on a prompt that will not come.
- **Right.** systemd sends Plymouth each unit's name as a status update when it becomes active
  (`manager_send_unit_plymouth`), so `systemd-cryptsetup@NAME.service` arriving is the unlock.
  `plymouth-switch-root.service` later sends the root-mounted call, kept as the same signal in
  case the status is missed. A disk opened by TPM2 or FIDO2 while the prompt is cancelled takes
  the same path.
- **Recovery key with dashes.** systemd-cryptenroll stores the key as typed in a key slot, in
  its printed form: 64 modhex letters in eight groups with dashes (71 characters).
  systemd-cryptsetup passes the typed text to libcryptsetup unchanged (`normalize_recovery_key`
  exists, but only homed uses it), so the key must be typed with its dashes. The grid counts
  only letters, so it fills the same either way; a key typed without dashes is refused as wrong.
- **Tab.** A Tab is an ordinary character to Plymouth: it reaches the validate callback and the
  script's keyboard callback, and is then added to the passphrase unless validate refuses it.
  Plymouth honours a refusal only when its console viewer is in use, which needs a working text
  label plugin (`label-freetype.so` or `label-pango.so` and a font) in the initramfs. Without
  one, Tab still switches the drawing but also types a tab into the passphrase.
- **Keyboard layout** is the xkb layout's display name ("English (US)", "German"), and only
  with the DRM renderer reading keyboards through libinput; on the frame-buffer renderer it is
  empty and the code never shows.

## The end

Two messages from outside, in this order:

1. `plymouth update --status=resolve`, as early as the system knows start-up is done: the
   first `ExecStartPre=-` of the greeter's unit, or a oneshot ordered just before it.
2. `plymouth quit --retain-splash`, as late as possible: right before the greeter takes the
   screen.

On resolve the loader waits for its resting moment (up to 2.9 s), fades over 0.6 s, and the mark
fades over 0.75 s from 0.3 s after: at most 3.95 s in all. If the loader never appeared (start-up
under 1.2 s) only the mark fades, at once (1.05 s). Plymouth's script plugin cannot hold back a
quit and draws nothing after it, so whatever of the resolve is left when quit arrives is cut:
on quit every sprite goes to 0, the retained frame is black, and the greeter fades in over it.
