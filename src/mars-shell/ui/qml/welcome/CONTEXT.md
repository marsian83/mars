# welcome: the first-login window

The panel `welcome` (a `Sheet`) over core's `welcome` state (INTERFACE.md 3.25e,
core/daemon/src/modules/welcome/CONTEXT.md). Facts the code can't show:

- The keyboard is on demand, not exclusive: while the window is up, the launcher, the lens, a
  password prompt (adding a fingerprint asks one) and any browser a row opens must all still
  take keys. The sheet takes the keyboard once when it shows.
- Core decides what is tried and when a try is over: `trying` turns on when the user asks
  (Try it, a click on the picture) or when the thing opens by its keys while the window is up,
  and back to null once it closed. The card steps aside (`Sheet.away`) for exactly as long, and
  for a row handing off to Settings (pairing a phone), which ends when the row is done, the
  Settings window closed, or Done is pressed. Only the pill stays, on its own layer
  (`welcome-aside`), which also holds the rover picture and the toast after an early close.
- Closing (Done, ×, Escape on the one page of a later login) always tells core
  (`welcome.close`): that call moves the stage, and closing with nothing left finishes the
  welcome for good. Core reads whether it is open from `ui.shown`. Escape on the first page of a
  first login does nothing, as in the design; Escape elsewhere is Back. Return presses the
  primary button: Try it on a key page not yet tried, else Continue.
- The apps page uses the Store's own plan and run flow (`PlanFlow`, design/parts/store). Its rows
  are the `store.app/*` pages of fixed catalog ids. LibreOffice is `org.libreoffice.LibreOffice`,
  Flathub's content linked to `libreoffice-fresh` by the curated file
  (`mars/.local/share/mars/store/curated/office.toml`): without that link the catalog has no LibreOffice
  app, since all of its Arch components claim the one package and so none keeps it, and a bare
  `pkg:` page has no icon. A page that answers `gone` (a catalog built before the link) is left
  out of its card.
- A fresh machine has no catalog and the Store window may never open. Welcome asks for the
  first download when the backend is ready and the catalog is missing. Once a download
  fails, the backend handles retries and `CatalogStatus` offers Try again, so a failure
  doesn't immediately trigger another request. A row waiting for its page has only `id` and
  `name`.
- The fingerprint row follows `fingerprint` while its page shows and, while the window is open,
  for as long as an add runs: core cancels an add once nobody follows. It asks for no name: at
  `naming` it saves the print under its default name (`Enrolment.finishByDefault`, as Settings'
  Escape does), and its words are `Enrolment`'s.
- The rows go Secure Boot, GitHub, Dictation, phone, fingerprint, core's order.
- The Secure Boot row follows `secureboot` while it shows and isn't hidden; its words, note,
  button and `busy` are `SecureBootState`'s (design/parts/secureboot), the same as Settings >
  Firewall's row. It finishes in place: Turn on asks core, which brings the password ask. Both restarts
  (into the firmware settings with `session.reboot_firmware`, and the pending one with
  `session.reboot`) ask first through the page's `Menu` under the button, as they restart the
  computer. Its sub line is always `SecureBootState`'s words, done too: core sends no `detail`
  for it.
- The GitHub row follows `github.account` while it shows and isn't hidden, as its siblings do;
  core reads the account at its own start, so the row is listed without a follow (a `gh`
  installed after core started shows from core's next start or follow). While a sign-in runs
  it follows for as long as the window is open: core ends a sign-in nobody follows. Core opened
  the browser and gh copied the code (`copied`; an older gh only prints it), so the row only
  shows the code (with Copy) and Cancel; hiding it ends the sign-in. While `finishing` there is
  nothing left to cancel: only the spinner shows.
- The dictation row follows `dictate.setup` while it shows and isn't
  hidden, for the ring's share and a failure's words; its words and button are the Dictation
  window's (`DictationState`, design/parts/dictation). A row's follow never depends on its own
  `done`: done is computed from what the follow brings, and the two then switched each other
  on and off. Hiding the row leaves an install running.
- Key pages draw the binding's own `ShortcutDemo` as the picture (`inputs: false`, the same
  scripts as Settings > Shortcuts); the shortcuts page's is the `shortcuts` demo (Settings
  opening on its search and rows). The picture sits under the close button's row, not under it.
- Pictures are never in qrc: they live in `~/.local/share/mars/welcome/` and load only while
  shown. `mars-albedo.webp` is NASA's Viking MDIM2.1 colour mosaic and `mars-relief.webp` a
  normal map made from the MOLA MEGDR elevation (both public domain, 2048x1024);
  `curiosity.webp` is the Curiosity rover's selfie at Mont Mercou, NASA/JPL-Caltech PIA24543,
  public domain (960x634).
