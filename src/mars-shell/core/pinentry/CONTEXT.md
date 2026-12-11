# mars-pinentry

A pinentry for gpg-agent: Assuan on stdin and stdout, the question itself asked by mars-core
(`pinentry.*` in INTERFACE.md). `/usr/bin/pinentry` gets here through
`root/etc/pinentry/preexec`.

- The test for gpg-agent as the parent only routes: the sheet says "GnuPG", so a program that
  runs `pinentry` by itself gets `pinentry-qt`. It stops nobody, since any of the user's programs
  can ask gpg-agent for a passphrase with its own text. gpg-agent is undumpable, so its
  `/proc/PID/exe` can't be read.
- gpg-agent fails the whole request when any of these gets an error: `OPTION ttyname`,
  `ttytype`, `lc-ctype`, `lc-messages`, and `SETDESC`, `SETPROMPT`, `SETERROR`, `SETREPEAT`,
  `SETOK`, `SETCANCEL`. An option nobody uses is therefore still accepted. It goes on without
  `GETINFO ttyinfo`, which only describes a terminal.
- gpg-agent ends a question early with SIGINT (its client went away, or a "touch the reader"
  message is over), and waits for this process to die before it goes on: SIGINT keeps its default.
- Its passphrase buffer takes one `D` line of up to 255 bytes; more, and it asks again saying
  the passphrase is too long.
- `S PIN_REPEATED` is what keeps gpg-agent from asking a new passphrase a second time.
- "Not confirmed" for an unknown certificate authority makes gpg-agent write it down as
  distrusted for good, so only a click on the `SETNOTOK` button answers it; Escape, a timeout
  or a shell that went away answer "canceled".
- Error numbers are libgpg-error's, with pinentry as their source (`gpg-error NUMBER` explains
  one).
