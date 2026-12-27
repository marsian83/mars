# qml/settings/apps

The Apps page: the list of apps, Default apps and Open at login.
What every page shares is in `../CONTEXT.md`; where the list comes from, `modules/apps/CONTEXT.md`.

## Where things are kept

- Nothing is kept here. `AppsFacts` joins four topics by desktop id (`apps.installed`,
  `handlers.defaults`, `startup.entries`, `dock`) and says in words what an app does; `AppsChanges`
  sends every change to the module that owns it.
- All four are `KeptTopic`s: followed while the page is on screen, drawn from the last answer when it
  comes back. Nothing is listed until all four have answered, or apps would change rows; one
  that can't be read (core only logs it) holds the list up for `othersWaitMs`, no longer.
- An app that is used (default for something, opens at login, in the dock) is always in the main
  list, whatever core says it came with: hiding what somebody uses would look like a loss.
- Two apps with one name both say where they are from.

## The list

- Rows are `RowsInView` (design/scroll/CONTEXT.md), so 400 apps make about as many rows as 20. All
  rows are as tall as one with a second line, which is why a hidden sample row is there to measure.
- Search looks at names only, without accents or case, also in what came with other apps. It is
  empty again when the page is left, and when a row is looked for: a search hides some.

## Default apps

- Rows in core's order; the page names the roles it knows. A pick holds (`HeldPick`) until the topic
  has it. A role's app shows even when it isn't among the choices (a terminal menus don't show);
  one with `installed: false` reads "Not installed".
- A role whose other types open elsewhere (`elsewhere`) says so, and its menu ends with "Use X for
  all images": `handlers.set_role` with the current app, held until the topic shows no other app or
  the call fails, so the line never flashes back.

## Open at login

- It lists what core lists, so an app that adds itself shows while the page is open. Remove shows
  only for core's `removable`. The dialog lists `startup.apps` fresh on each open and shows a
  failure in its own line. Mars's own daemons are in Activity ("Mars services").
