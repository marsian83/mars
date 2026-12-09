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
  parent: no polling, no timer).
- Once: root's folder can't be written by the user, so what was shown is kept in
  `$XDG_STATE_HOME/mars/undone-seen`, the notice's `kept` (`@undone-DATE`, unique per undo). It
  is written after the post, so a core that died between the two shows the notice again rather
  than never. A later undo has another `kept` and shows again.
- A dev or test core that may not act only logs what it would post and remembers nothing.
- The notification is normal urgency: it toasts for the usual time and stays in the center. Its
  only action is the default one (a click on it, no button): `store.open {page: installed}`,
  where the skipped packages are listed and Install Anyway is offered.
