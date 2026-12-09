# undone

Tells the session, once, that an update was undone (src/mars-undo/CONTEXT.md). No topics and no
verbs: it posts one ordinary notification through `notify.post` (app "Software Update").

- Source: `/var/lib/mars-boot/undone-notice` (`MARS_BOOT_STATE_DIR` moves the folder for tests),
  written by root's `mars-undo after` at a good boot, mode 0644. The module only reads it. The
  packages held back are the lines of `held` in the same folder; a missing or empty file adds
  nothing to the words. `held` must be written before `undone-notice`, which is the last write of
  `after`: the module reads `held` when it sees the notice and does not watch it.
- Boot order: `after` may write the file after core started, so the module reads it at start and
  again on every change of that one file (`StateFileWatch`, inotify on the folder and its
  parent: no polling, no timer).
- Once: root's folder can't be written by the user, so what was shown is kept in
  `$XDG_STATE_HOME/mars/undone-seen`, the notice's `kept` (`@undone-DATE`, unique per undo). It
  is written after the post, so a core that died between the two shows the notice again rather
  than never. A later undo has another `kept` and shows again.
- A dev or test core that may not act only logs what it would post and remembers nothing.
- The notification is normal urgency: it toasts for the usual time and stays in the center. It
  has no action: the Store doesn't list held packages, so there is nothing to open.
