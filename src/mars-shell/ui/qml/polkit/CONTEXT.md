# qml/polkit

The password sheet, for polkit and for gnome-keyring. Core's sides are the `polkit` and `keyring`
modules (`core/daemon/src/modules/{polkit,keyring}/CONTEXT.md`): the sheet shows the first
`auth` row of `prompts` and answers with `prompt.answer` / `prompt.cancel`. `source: "keyring"`
marks a keyring row.

- Main.qml follows `prompts` and opens the slot when an `auth` row appears; the sheet closes
  itself once no `auth` row is left. A second request waits in core, so the sheet goes straight
  on to it without closing.
- Who is asking leads (`AppBadge`): the row's `requester` app icon in the badge's place, a small
  key (keyring) or shield (admin) badge on its corner, and a headline with its name ("Chromium wants
  to unlock the “login” keyring", "Chromium wants to create a keyring" or "… change the password
  of a keyring" by core's `purpose`, "Ghostty wants administrator access"). An app with no icon: the
  apps glyph. No app (a script, a service): a terminal badge and the process name. No requester: the lock badge and the old
  headline. Process, pid, command and the polkit action or keyring sit folded under Details
  (closed again for each new request).
- Placeholders, all here: a keyring's is "Login password" for the keyring named `login` (PAM
  unlocks that one by name with the login password, so it is that password), "Passphrase" for
  any other, "New password" when one is being made; polkit's is PAM's prompt when it asks
  something other than a password, else "Your password", or "Password for USER" when polkit asks
  for another user (`as_other`).
- Keyring extras: `ask.new` shows a confirm field and holds the answer until both match;
  `confirm: true` hides the field (Enter answers yes); `choice` is a CheckLine sent as `chosen`;
  `continue`/`cancel` relabel the buttons.
- A system-modal sheet (`Sheet.systemModal`): a frost on every screen, and a click on any of
  them does nothing.
  Escape and Cancel send `prompt.cancel`; the sheet closes when core takes the row away.
- The field is enabled only while the row is `asking`, and the main button only with text in it:
  an empty password is a failed login to PAM (faillock). Core refuses one too. A new keyring
  password may be empty, but only a click on the main button sends it (Enter in the fields
  doesn't), and gnome-keyring's "store unencrypted?" confirm that follows (core's `blank_confirm`) is asked like
  `askBeforeDestroying`: Cancel is primary and takes the keyboard (Enter keeps), Continue is red.
- A rising `failed` on the same row shakes the card (WOBBLE, `Tokens.shakeKick` px/s); the red
  error stays until the next answer.
- The status line is one line: "Checking…" while checking, else a mismatch, core's `error`
  (red) or `info` (why a fingerprint step ended comes here).
- `ask.echo` is honoured (shown as typed).
- `send polkit preview` shows the sheet with a preview request (Ghostty running pkexec) and no
  row behind it; it never reaches core, so nothing can be answered. `send polkit preview touch`
  shows it in the fingerprint step; Use Password or a letter there turns the preview to asking.

## Fingerprint step (`touching`)

A polkit row in `touching` waits for the reader (the PAM side: `modules/polkit/CONTEXT.md`). The
sheet then shows the `FingerprintMark` in the field's place, the status line says "Touch the
fingerprint reader" (core's `error` after a miss, a neutral "Try again" in the line's quiet tone:
pam_fprintd's retry hints and real misses can't be told apart, so the ui adds no words of its
own; only a refused Use Password is red) and the buttons are Cancel and Use Password. There is no field and no primary button, so nothing can send an empty password.
- Use Password, or any typed letter, sends `prompt.password`; letters typed until the row is
  `asking` are kept and become the start of the field. A refusal (`unavailable`) shows in the
  status line and drops them; the row stays touching.
- A rising `touch.misses` calls the mark's `refuse()`. The sheet gets no `reading`: the reader is
  pam_fprintd's, not core's.
- Mark and field are both made with the sheet (`AuthEntry`) and crossfade. `AuthEntry` is a
  `Grow`, so the room between them glides on GLIDE and the Glass follows it frame by frame
  (`CardFollows`) instead of running its own FIT over it. The field takes focus a turn after
  the row turns `asking` (`Qt.callLater`): the Fade and the field are enabled by the same
  change, and a disabled field can't take focus.
