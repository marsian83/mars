# welcome: the first-login window's state

The contract is INTERFACE.md 3.25e; the window is the ui's `welcome` panel. Facts the code
can't show:

## Stages and the file

- A missing `welcome.json` is `finished`: every machine set up before the welcome existed stays
  quiet. setup.sh writes `{"stage": "first"}` only on a run that found no
  `$XDG_STATE_HOME/mars`, which is how a machine new to Mars is told apart. A file that doesn't
  parse is `finished` too, and nothing is written while nothing changed, so a finished machine
  never gets the file. The live ISO's user had setup.sh run in a fresh home, so `live-root`
  removes the file there: the live session never shows the welcome.
- A stage becomes `finished` only when the user closes the welcome with nothing left (they saw
  "All set", or pressed Done), never at a login: `link` and `fingerprint.reader` may not have
  published when the ui connects (mars-link not yet on the bus, the reader still being asked),
  and finishing on that would drop their rows for good. With stage `after` and nothing left,
  nothing shows (no note, no launcher or Settings entry) until a row is left again. Nor the
  moment the last row is done or hidden: a hidden row's Undo (`welcome.unhide`) must still
  bring it back.

## Once a login

- The login's step (open the welcome, or post the note) waits for the ui's first connection
  (`ui.shown`'s `ui`): `ui.open` needs a ui. It is marked by `welcome-greeted` in core's own
  folder (`$XDG_RUNTIME_DIR/mars`, emptied at logout; `util::first_this_login`, as the login
  sound), so a core restart or a setup.sh redeploy in the same login neither reopens the
  welcome nor spends one of the three notes. A finished machine never asks.
- A note counts only when `notify` was there to be told.
- The ui going away while the welcome shows drops a try (its pill went with it), and the welcome
  is sent `ui.open` again when a ui comes back.

## Open, and what is followed

- `open` is the panel in `ui.shown`, not a flag of core's, so it can't drift from the panel.
  Until the panel shows after a `ui.open`, the ask is kept (`asked_open`): a second toggle then
  closes, and a ui that comes back reopens it.
- Zero idle cost: the showing topics (`ui.shown`, `settings.window`, `settings.page`) are
  followed only until the login's step is done, through the first stage, while the welcome is
  asked or shows, and while a try runs. The row topics (`secureboot`, `github.account`,
  `dictate.setup`, `link`, `fingerprint.reader`, `fingerprint`) only while the stage isn't `finished` (the launcher and Settings read `left`)
  or the welcome is open; rows are rebuilt only when one of them changed, or a row was hidden.
  A finished machine follows nothing after start. Starting to follow reads the topics at once,
  so a change made before the follower existed isn't missed.

## Rows

- Read from the owners' topics, never from hardware. `fingerprint` lists prints only while a
  client follows it (reading wakes fprintd, which nothing does unprompted), so a row seen done
  is kept in `done`, and the panel follows `fingerprint` while the row shows, which also lets an
  existing print mark it done. Its `detail` is only there while the owner's topic says it.
  `fingerprint.reader` can't say whether prints exist: they are in `/var/lib/fprint` (root's,
  0700) and only fprintd lists them, so asking at login would wake fprintd on every login of a
  machine with a reader. A print made with `fprintd-enroll` therefore counts as left until the
  welcome's row is shown once.
- Dictation needs a Copilot key to be worth a row. Whether the machine has one is the
  installer's key record (it asks for a press), read by the input module's `CopilotKey`: a
  record that doesn't parse is no key. Read once at start.
  The row maps `dictate.setup`'s one `state` (todo for off and failed, busy for installing,
  done for ready, no row for unsupported) and derives nothing itself.

- Secure Boot's row is `secureboot`'s `applies`, its `state` mapped as it stands (todo for
  every state but on, so a state added later still shows; busy while `enrolling`; done when on,
  with no `detail`: the row's words are the ui part's, `SecureBootState`): pending is left, as
  only a restart finishes it. The secureboot module asks its root helper only when followed or told,
  so while the rows are followed and its topic says `read: false`, this sends it
  `secureboot.read` (internal follows don't count as followers). Seeing the unread topic rather
  than telling once at follow time also covers a secureboot module that starts after this one.
  A read that failed shows `read` with `unavailable` and no row; that is asked again once each
  time the welcome opens (`SecureBootAsks`), never on its own answer, so a helper that keeps
  failing can't start a loop.

## Tries

- A thing opening while the welcome is open and nothing is tried counts as a try of it: that is
  the user pressing the keys on the page instead of Try it. The Settings window shows no
  surface, so Shortcuts opens with a new `settings.page` naming it (`opens` grows with every
  ask) and closes with the window.
- A thing opened and closed again between two wakes of the follower is not seen: `ui.shown`
  carries only the present set. The try then waits, and the pill's Cancel ends it. The loop
  only waits on the state file's save, so the window is that long.
