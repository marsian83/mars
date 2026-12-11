# qml/openwith

The prompt for a file no app opens (core: `core/daemon/src/modules/handlers/CONTEXT.md`, the
`open.install` prompt of INTERFACE 2.9). It is a `Sheet`, so it comes from the shell process
whether or not Files is open, and `Main.qml` opens the slot when such a row appears in `prompts`.

- Install is the Store's own flow: `PlanFlow` (`store.plan`, the plan and consent sheets,
  `store.run`, progress from `store.job`), as the welcome's apps page uses it. The app is a
  catalog id from core's suggestion table; the page is `store.app/ID`, and Install is enabled only
  once the catalog is ready and that page is (and the app isn't installed). Until the page has
  come, or the page has no app and a newer catalog is downloading (`store.catalog.refreshing`), it says it is checking, never that the Store has no app: `store` may still hold the
  previous backend's `ready`. Every prompt asks once for `store.catalog`, which downloads only a
  missing or day-old catalog, since core asks for it only while the Store window runs. With
  nothing to install (no such app, no internet, no Store) the Install button goes, and Close (and
  Show in Files when core offered it) stays.
- Nothing installs before the press on Install and the Store's own confirmation.
- When the job for that app ends `done` and the prompt is still on screen, the file is opened with
  `handlers.open {without_offer: true}` (without it a type the new app doesn't declare would raise
  this prompt again) and the prompt goes. A different job already ended when Install was pressed
  is ignored (`staleJob`). A closed prompt takes no part: the install carries on in the Store's
  backend (it outlives its followers), and nothing opens or pops up afterwards.
- Cancel, Escape and a press outside all send `prompt.cancel`, which is the only thing core does
  with the row. Show in Files is `spawn.open {without_offer: true}`.
- File names are core's text shown as plain, middle-elided text.
