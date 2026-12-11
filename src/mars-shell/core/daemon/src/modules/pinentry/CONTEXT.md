# pinentry

GnuPG's passphrases, asked in the shell's own password sheet (INTERFACE 3.5c). gpg-agent runs a
pinentry program and speaks Assuan to it; `mars-pinentry` (core/pinentry) is that program and
asks here over core.sock.

## What it defends, and what it can't

- Any program of the user may ask gpg-agent for a passphrase with its own description, error and
  button labels, and any may connect to core.sock as ctl and ask here directly. So the caller's
  text is hostile. The worst prompt anyone can raise says GnuPG and wants a GnuPG passphrase: it
  must not pass for the administrator or login keyring prompt, whose passwords are worth more.
  That is why nothing of the caller's is in the headline, and why `text.rs` drops the bidi
  characters that could make a line read differently from what it is.
- The requester's name and command line are the caller's text too: a process names itself.
- There is no gate on who asks. gpg-agent makes itself undumpable, so its `/proc/PID/exe` can't
  be read even by the same user, and the only names left (`comm`, argv) are whatever a process
  calls itself. keyring gates its caller because what it asks is the login password; a program
  that reaches this sheet learns only what the person types into a sheet that says GnuPG, and a
  program of the same user could draw such a window itself. `mars-pinentry` looks at its parent's
  `comm` only to choose which pinentry runs.
- The passphrase is in core's memory and in the one reply, nowhere else. `cmdlog` hides
  `prompt.answer`'s text; replies are never logged.

## Why not through the keyring prompter

pinentry-gnome3 asks through gcr's prompter, which core already is. The keyring module takes a
`BeginPrompting` only from gnome-keyring itself (keyring/CONTEXT.md); letting pinentry in would
let anyone in, and a sheet on that path may be asking for the login password.

## Protocol facts

- A session is a connection, not a key: `mars-pinentry` lives for one gpg-agent request, which
  may ask several times (a wrong passphrase, "this passphrase is weak").
- gpg-agent never says that a passphrase was right. It asks again with an error or hangs up, so
  the row stays `checking` until one of them.
- Closing the connection is the only end that always comes (gpg-agent kills its pinentry when
  gpg is interrupted), which is why a session hangs on `Reply::caller_gone` from its first
  command, and why a command without an id can't begin one.
- Nothing in Assuan marks a smartcard's PIN but the words PIN or PUK, in capitals, in the prompt.
  A new PIN is `pin` with `ask.new`, so the sheet still words it as a PIN.
