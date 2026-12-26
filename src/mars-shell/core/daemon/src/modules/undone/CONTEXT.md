# undone

Tells the session, once, that an update was undone (src/mars-undo/CONTEXT.md). No topics: it
posts one ordinary notification through `notify.post` (app "Software Update"), and its one verb,
`undone.note_answered`, is that notification answering (notify's `answer_to`).

- Source: `/var/lib/mars-boot/undone-notice` (`MARS_BOOT_STATE_DIR` moves the folder for tests),
  written by root's `mars-undo after` at a good boot, mode 0644. The module only reads it. The
  count of packages held back is the notice's `waiting`: the held packages the restored system
  has installed (a held package the system lacks only stays out of later installs). It can be
  more than Installed's skipped count, which leaves out a package no repo offers at or below the
  undone version. A notice from before
  `waiting` existed counts the lines of `held` in the same folder instead; `held` is written
  before `undone-notice`, which is the last write of `after`, so the module reads `held` when it
  sees the notice and does not watch it.
- Boot order: `after` may write the file after core started, so the module reads it at start and
  again on every change of that one file (`StateFileWatch`, inotify on the folder and its
  parent). If notify is starting, restarting, busy or drops the reply, the notice is read
  again after 5 seconds. A new notice takes precedence. There is no timer after acceptance
  or when the session has no notify module.
- Once: root's folder can't be written by the user, so what was shown is kept in
  `$XDG_STATE_HOME/mars/undone-seen`, the notice's `kept` (`@undone-DATE`, unique per undo). It
  is written only once `notify.post` answers successfully. A queued command can still be
  refused or lost. The same key on a retry replaces a live note if only the answer was lost.
  A later undo has another `kept` and shows again.
- A dev or test core that may not act only logs what it would post and remembers nothing.
- The notification is normal urgency: it toasts for the usual time and stays in the center. Its
  only action is the default one (a click on it, no button): `store.open {page: installed}`,
  where the skipped packages are listed and Install Anyway is offered.
- `kind` tells undos from Update History (the `history` module) apart; a notice without one is
  the automatic undo after a failed start. `undid`: "3 updates were undone" / "The update was
  undone", with `count` the updates undone, and "…redone" when `redo` is true (the point undone
  to was a "Before you undid it" one). A redo brings the newer packages back, so it holds none
  and its notice has no held-packages line. `not-undone`: the computer started without undoing (a
  cut before the one-shot, the main entry picked by hand, an image the firmware refused), so
  nothing is held. Both open Settings > About at the Update History row
  (`settings.open {page: about, row: "Update History"}`, through `undone.history_answered`).
  Every kind is shown once per `kept`, so a `not-undone` notice, which keeps no snapshot, still
  carries a `kept` that names that one attempt.
