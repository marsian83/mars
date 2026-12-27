# qml/settings/apps

The Apps page: the list of apps, one page for the app that is open, Default apps and Open at login.
What every page shares is in `../CONTEXT.md`; where the list comes from, `modules/apps/CONTEXT.md`.

## Where things are kept

- Nothing is kept here. `AppsFacts` joins four topics by desktop id (`apps.installed`,
  `handlers.defaults`, `startup.entries`, `dock`) and says in words what an app does; `AppsChanges`
  sends every change to the module that owns it. Notifications, Windows' Always solid list and the
  dock show the same setting, so a change made there moves the switch here.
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

## An app's page

- One `OneAppPage`, given an app; its rows exist only while it shows. It keeps the last app it had, so
  the page still has its name while it slides away after a removal.
- Always solid goes by window class and the page by app. A class is taken only from core (the list
  in effect, Mars's own list, open windows), never guessed from the launcher; without one the row
  asks to open the app, or says that the list is full (core keeps 32). A class stays known while Settings is open, or switching Off with the
  window closed would take the switch away. A terminal app has no such row: its window is the
  terminal's.
- Colours is for the browsers Mars themes (`themed_browser`). It is one setting for all of them, so
  a line names the others. Translucent is Zen's alone. A site keeps its own switch while Websites is
  off, so turning Websites back on restores each as it was.
- In Zen (`BrowserFeatures`) switches what Mars adds to Zen (`share/mars/browser`). Core lists the
  features by id; the words are here, so a new one needs its words too.
  Automatic picture-in-picture needs Picture-in-picture, in the browser too (`features.sys.mjs`), so
  its switch is off and faded while that one is off; its own choice is kept.
  Scroll to top is a place rather than a switch, so core sends it beside the list.
  Without Zen a search for its rows stays on the list.
- Opening on an app that isn't in the list shows the list and waits a moment (`revealWaitMs`): core
  first sends the list of last time, and the app may have been installed since.
- Notifications leads to the app's row there, so it is a link only once core lists the app.

## Removing (`AppRemoval`)

- The plan comes first and the question is made from it: every app that goes, and what it frees.
  After "Remove" it is planned again; the same packages run, another list is asked about again.
  While the password prompt is open packages can still change, and the root helper works the list
  out for itself then.
- The button turns only once "Remove" is agreed to, or while a plan is slow. Behind the open
  question it is still "Remove…". A press while the plan is made or the question is open does nothing.
- Every package that goes with an app is one nothing else needs, so the question counts them in
  what it frees and names only other apps.
- Leaving the page takes the question back. Once agreed to it goes on, as in the Store, unless the
  second plan has another list: then there is nobody to ask, and nothing is removed.
- The page leaves when the app is gone from core's list, whoever removed it.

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
- On an app's page the switch is one call (`startup.set_app`), whatever entries the app has.
