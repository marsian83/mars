# qml/settings/system

Settings pages under the System heading. Activity's notes are in `activity/CONTEXT.md`;
About and Games are in `../CONTEXT.md`, About's Update History below.

- Accessibility (`AccessibilityPage`, `accessibility/`, core `accessibility`, INTERFACE 3.1i1) names what would help, never a
  condition. Everything in its folds but Same sound also has a page of its own (Fonts, Pointer, Keyboard & Mouse, the
  Sound panel): one setting shown twice, through the same row (`design/parts/settings`, `design/rows/BalanceRow`), so a
  change to one belongs in that row. Its pointer size is tried like Pointer's, Save bar and all.
  - A closed fold (`UnfoldingRow`) says under its title what differs from the default. Shake off isn't said there: it isn't a size.
  - Balance is the default output's. While Same sound is on and its fold is open the page follows `audio.streams` and `audio.sinks`, to name one
    app that plays on another output, where Same sound doesn't reach (one aimed at an output that is gone plays on the default); nothing watches for that otherwise.
  - The colour row sends a pick of the colour already chosen too: a pick is how one sees the flash.
- Update History (`UpdateHistory.qml`, core `history`, the undo points mars-undo keeps): About
  follows the topic; its hero's "updated yesterday" is the topic's `updated` (the last system
  update), else when setup.sh last ran. The "Update History…" row opens the list, a `WindowDialog` as Arrangement's
  Advanced is. The words for every row, question and state live once in `UpdateHistoryState`,
  as `SecureBootState` does for Secure Boot. Rows come in core's order (newest first), kept per
  point number (`KeyOrder`), so a publish (pacman's lock, a re-read) never remakes a row under
  an open question and the confirm hands focus back to the row it came from. A row's button
  names `undoes`, the updates picking it undoes; the newest names its kind ("Undo Installing
  Steam…"), and a "Before you undid it" row names `redoes` ("Redo 2 Updates…"), whose question
  says what comes back. While an undo is armed (`undoing`) no row
  has a button, the "Before you undid it" point made for it (`undoing.before`) is left out, and
  `UndoingRow` (in About and the list) offers Restart Now (`RestartAsk`, as Secure Boot's restart
  is; off while Don't Undo runs; a refusal goes to its owner through `restartFailed`) and Don't Undo (`history.cancel`, no
  password). A `blocked` reason
  is one line and takes the buttons away. The question is `ConfirmDialog.askWithAlternative`:
  Undo and Restart sends `history.undo_to` and then `session.reboot`, At Next Restart only the
  first. At Next Restart is the default (Enter), and the words end with Restart Now's "Save
  your work first." The password ask is core's polkit agent; a refusal is core's line under
  the list.

- Date & Language (`system/RegionPage.qml`, core `region`, INTERFACE 3.25b) follows `region.page`
  only while shown, because core works it out only then.
  - A row's list is searched in core, one request at a time with only the newest
    query waiting (`NewestCall`). It holds at most 60 cities, so typing never makes hundreds of rows.
  - The map picks a city only while Time zone is open. Otherwise a click opens that row, so a stray
    click never changes the zone.
  - With network time off, the clock's turned minutes stay in the page until Set Clock sends them
    as a distance (region/CONTEXT.md says why). Turning past midnight moves the day.
  - The samples under Formats come from Qt's own locale data, so they can be shown before that
    locale is made. A locale only glibc has shows its paper size alone.
  - "Cities from GeoNames" under the city search is the credit CC BY 4.0 asks for: keep it.

- Extensions (`ExtensionsPage`, core `ext` and `ext.status`, INTERFACE 3.25i) is one list, whatever
  an extension does: those that stopped or need you first, then by name. The order is held while a
  row is open, so nothing moves under the pointer, and a move is shown (`Resorted`). An
  installed one's package name is the row's `package`; its picture is the theme icon of that
  name, which the package installs into hicolor (its SVG, or a 128 px PNG of a device it is for).
- A row's second line and its one main button come from `ExtensionStanding`: what is true now
  (off, stopped, its own status line, its devices), else what the extension is for. The words that
  say it stopped come from core, never from a failed command. The switch is `ext.switch`; Activity
  switches the same extension through `activity.feature`, which core hands to `ext.switch`, so the
  two never disagree.
- The page keeps the last `ext`, `bluetooth` and `bluetooth.devices` it had: core restarts itself
  after an install or a removal, and until each module publishes again its topic is empty and not
  ready, which would empty the list for a moment.
- "Through Mars, it can" is the manifest's `uses` in plain words (`ExtensionUses`, one table; a name
  missing from it shows as written). It is what Mars lets it ask for and nothing more is claimed: an
  extension is a program with the person's own rights (docs/EXTENSIONS-PUBLIC.md), so the page never
  says it is limited to that list.
- An offer row stands at the top for a paired device whose `product.extension` isn't installed, one
  per extension, only while Bluetooth is on. Get is `PlanFlow.ask("install", "pkg:mars-ext-ID")`.
- Following `store.job`, `store.extensions` or a `store.app/*` page makes core run the Store's
  backend, so the page does only while a row is open, an offer shows or a job of its own runs.
  Remove shows only while `store.app/pkg:mars-ext-ID` says `removable`, and asks first under the
  button, with the size it frees.
- One job at a time (`ExtensionJobs`): while one is asked or runs, the other rows' Get and Remove are
  blocked. Remove is `store.plan {kind: packages, title: NAME, remove: [mars-ext-ID]}`: a packages
  job is found again by its title, so a Settings window opened mid-job still shows it once that row
  is open; an install is found by its app (`jobApps`), so its offer shows it at once. A done job is shown until `ext` agrees (core restarts in between), 15 s at most; a
  job's failure is the page's banner (`ext.job`).
- "Get Extensions" (beside the page title, there with or without extensions) is
  `store.open {page: "extensions"}`, See in Store `store.open {page: "app:pkg:mars-ext-ID"}`, and the
  Open buttons `ext.open`.

- Storage (`StoragePage`, core `storage`, INTERFACE 3.1o4a) follows its topics only while shown, as core counts exactly as long as
  `storage.disk` is followed. It keeps the last numbers it had, so a window that comes back shows them until new ones arrive.
  - Core decides which rows there are, what is safe and in which order they come. The page has the words (`StorageWords`)
    and nothing else: an id it doesn't know shows as written.
  - A number from the last count is fainter, one that isn't there yet says "Counting…". The line under the bar explains it.
  - A safe row says the size that can go. What a program uses is in the line under the title. A row that is all in use says so and
    keeps its size.
  - Remove (`StorageRemoval`) asks core for the row and shows `storage.removing`; only the Trash asks first, with the same words as in Files, and
    empties home's Trash alone, as that is the size the row shows. App downloads ask for the password; what the helper refuses the row says in words (`whyFailed`).
  - `storage.inside/ID` is followed for an open row and for the rows under Worth a look, whose dates and paths come from it.
  - Rows open in place where core has something to list, or go to Files (›) where core gave a folder.
