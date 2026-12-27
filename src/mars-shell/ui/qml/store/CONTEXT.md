# qml/store: the Store window

`StoreApp` is the root of `mars-ui --app store` (app id `com.marslinux.store`, lock `store.pid`),
started, raised (`store.raise`) and closed (`store.close`, on `store.events`) by core's `store`
module, as Settings is. Words: `src/mars-shell/GLOSSARY.md`, "Store". Topics and commands:
`core/INTERFACE.md`, `store`.

## Catalog recovery

Store and Welcome share `CatalogStatus`. The backend owns the retry timer and reconnects.
Try again also covers a damaged download, which waits for a manual retry. A failed refresh
leaves the last checked catalog visible.

## Pages

- One `Loader` shows one page: `SearchPage { query }` while the search field holds text, else the
  sidebar's place: `TodayPage`, `InstalledPage`, `StoreExtensionsPage` (`store.extensions`),
  `CategoryPage { category }` (an item of `store.categories`). Moving between two categories keeps the same `CategoryPage` and changes
  its `category`: the page resets its own scroll and chips when that changes. Typing keeps the
  same `SearchPage`; it sends `store.query` itself. `recent` (Today's "See all") shows
  `RecentPage`; Escape there goes back to Today.
- An app opens in `AppPage`, one page for every kind of app (rich or bare, repo or AUR,
  installed or not decide which parts show), inside the one `Expand` over the page area (the
  offline line stays above it). A row's `aimed` prepares it (StoreApp keeps the id and the
  row's icon and name so the header shows them at once and Expand can measure them before the
  app's data arrives), `picked` opens it; Enter gives
  only `picked`, which prepares and opens together. The page asks for screenshots only once
  Expand rests. Typing, the sidebar and Ctrl+1 / 2 / 3 change the view behind, so the page
  leaves (`Expand.leave`: fades over the new view) instead of flying into a card; picking the
  place already shown, with no search, is going back to it and flies home (`stepBack`).
- Two columns while the page is at least `storeTwoColumnsFrom` wide and has a main column
  (screenshots, description or release notes); else one column, and a bare page's
  Information sits right under the header. Installed apps show release notes above the
  screenshots.
- A page is a `FocusScope` and owns its padding (`Tokens.storePageTop`, `storePageX`,
  `storePageBottom`; the app page `storeAppX`, `storeAppTop`, or `storePaneTop` in the search
  pane). The `store*` spacing tokens are the settled mock's numbers. The offline line sits in that padding and pushes the page down while shown.
- Sidebar switches, Ctrl+1 / 2 / 3 and typing are instant by decision: no motion.
- Category and Extensions rows sit in pairs (`AppPairList`, which both pages are: `RowPair`, one ListView delegate per line of two) rather than a
  GridView: a name wraps to two lines, and a grid's fixed cell height would clip it or leave
  every row as tall as the tallest. One column below two `storeRowLeast`. The lines are a
  `RowLines` over the topic's `rows`, never `Topic.list`: each icon that lands is a row update,
  and a whole-array model rebinds every shown row per update and resets the view as the list
  grows; `RowLines` redraws only the changed line and adds lines at the end. The list reuses its
  lines (`reuseItems`): a line of two `AppRow`s is dozens of items and fifteen springs, and
  making and dropping one for every line scrolled past cost more than the frame. A row given
  another app jumps its motion to rest (`AppRow.appId`), so a reused line never plays the last
  app's install ring.
- `InstalledPage` lists `store.installed.rows` in one list: the first `updates.apps` rows are the
  waiting app updates ("1.2 → 1.3"), then the `held.apps` skipped apps (the packages an undone
  update brought or pacman is told to ignore, word "Skipped" in GLOSSARY.md), then every installed app by name (version ·
  size), with a heading over each part only while updates wait or something is skipped. A
  skipped row says "UNDONE came in an update that was undone · INSTALLED installed" (core's
  versions without epoch or pkgrel; it never blames the package), or "OFFERED is ignored in
  pacman's settings" when `held.undone` is null (no Install Anyway then), and wears a
  "Skipped" `StatusPill` instead of its button (`AppRow.pill`); it is an ordinary row for the
  keyboard cursor and still opens the app. The other waiting packages
  (`store.installed.system`, skipped system packages last, with `held: true`) are one folded
  line under the Updates part: "2 system packages · 1 skipped", or "1 system package skipped"
  when only skipped ones are left (in the delegate that starts "All apps", so the page keeps one
  list). The summary is core's (`installed.summary`) whenever anything waits or is skipped, so
  it never says up to date with a package skipped; Update all and the badge count only real
  updates (AUR ones too). An AUR update's row (`aur: true`, after the repo ones) wears an "AUR" pill
  and, when its scripts changed in a way worth reading, core's `mark` in orange, beside its versions;
  it keeps its button. The same app under All apps wears neither. The fold is `PackageFold`, the
  plan sheet's package list too: its lines are a `ScrollList`, so a long list makes only the lines in view. Update all becomes
  `UpdateProgress` while an `update_all` job runs: its stage in words, Cancel (off while pacman
  changes the system, back between builds) and the bar.
- A row's menu (right click, Menu key) holds "Install OFFERED Anyway…" for a skipped row (the
  version pacman would install, which may be below the undone one) and Remove for rows with
  `removable` true, skipped or not. Remove asks again with `Menu.confirm`. Install Anyway asks
  only once the plan is back (`PlanFlow`, its `ConfirmDialog`), because only the plan knows the
  other skipped packages it needs ("It also installs icu 78.1, skipped too."); `Menu.confirm`
  can't hold it either: its heading is one unwrapped line and its one choice is red, and this
  puts a version back rather than destroying anything, so the dialog's button is the primary
  one. Both go out as `StoreApp.planAsked(kind, id)`: `remove`, `install_anyway`.
- The window opens on the page `store.page {page, opens}` names (`today`, `installed`,
  `extensions` or `app:ID`, the last two from Settings > Extensions: Get Extensions, and See in
  Store, whose app page opens over the page shown with no row to grow out of) and
  follows it while open, as Settings does with `settings.page` (`ui/qml/settings/CONTEXT.md`
  for why a topic, why `opens` and the core session). Unlike Settings it answers
  `store.page_taken {opens}`, and core names no page again, so a Store started later without a
  `store.open` (mars-ui restarted, a toggle) never jumps to it. The undo notification uses it.
- The search pane's `AppPage` has no Back (`backShown: false`): the result list is beside it.
- A click on a screenshot (`AppPage.shotPicked`, from the Expand page and the search pane alike)
  opens `ShotViewer` over the whole window: Inbox's viewer built again from the shared parts
  (`BlurredCover` over the window's `body`, `MediaStage`, `MediaStrip`, `ZoomableShot`), in this
  process. It asks `store.shot` for every shot of the app when it opens (cached ones answer at
  once) and takes the keyboard, so Escape closes it before `stepBack` sees anything; focus goes
  back to what had it. Ctrl+1 / 2 / 3 close it with the page behind.
- A screenshot is decoded once for every place that shows it: `ShotPicture` (card, strip and
  the viewer's stand-in) asks for `storeShotDecodeHeight` whatever its box, so the pixmap cache
  key (path, size, crop) is the same and a shot already on screen is Ready at once. Only a
  picture that went through Loading shows its BlurHash and fades in; one Ready at once shows
  straight away. `StoreShots` keeps every `store.shot` answer (url to path or failure) for the
  process, so the page's strip and the viewer know a path the card or strip already asked for
  without waiting for the core. The page's strip still asks only once Expand rests; a path
  already known shows before that. The viewer shows that same decode under the full-size one
  (`ZoomableShot`), so opening it never starts from the BlurHash.
- Search is always split: results left, `SearchPane` right with the picked result's `AppPage`
  (apps and `pkg:` rows alike). A pick crossfades the pane (two `Fade` slots); the default pick
  (the first result, while typing) swaps in place. When the window is too narrow for the pane
  (`storePaneLeast`), the pane hides and picks go out as `picked` for Expand, as rows elsewhere.
- `store.results` is one state for every query. The window owns the generation across pages.
  The page accepts only the last `gen`, `text` and VAUR flag it sent, so it never shows an older page's results or a stale
  query's; until then the previous answer stays drawn. With `packages_first` the packages lead
  under "Packages" and the apps follow under "Apps"; otherwise apps lead and the packages sit
  under "Other packages".
  The result list's model is the entry count, not the arrays: a ListView given a new array
  rebuilds every row and jumps to the top, and the same answer comes again each time icons land.
  Only a new `gen` puts the cursor and the list back at the top.
- The VAUR filter starts off on each launch. Switching it clears the old rows immediately.
  Repo results stay visible during a check and on failure, with a retry on failure. Clearing
  the field cancels a check even as the search page goes away. Down from the field focuses
  the current result. The version label says only what search knows.

- A row, card or app page whose app has `extension: true` (core decides: the package is
  `mars-ext-*`) wears `ExtensionMark`, an "Extension" `StatusPill`, before its summary (the
  page head: under it), as tall as the summary line in a row so a pair's lines stay even. With no
  icon or glyph of its own it shows `glyphExtensions` (`Format.storeGlyph`). Installed, its
  button is Settings (`settings.open {page: "extensions"}`), not Open: an extension has no
  `.desktop` file. Nothing else about an extension differs in the Store.

## Firmware updates

- Rows are `store.installed.firmware`, one `FirmwareRow` per device, in `FirmwareUpdates` after
  the package rows of Updates (the delegate that holds the system fold, after it), never part
  of Update all, each with its own Update (`ProgressButton`) and no confirmation: the
  installer's password prompt is the second step, and the quiet line under the button says it
  can't be undone from Update History. The release notes fold under "What's new". With no
  catalog yet (no app rows: the firmware read doesn't wait for one) the part sits in the
  header under its own "Updates" heading. They are not rows for the page's keyboard cursor:
  Tab reaches each row (the Menu key opens its menu) and its buttons. A row's open "What's new"
  is kept on the page (`openNotes`, by device id), since the list rebuilds its delegates.
- `FirmwareRun` is the one `store.run {kind: firmware}` sender (Update, Install Anyway, Try
  again): it holds the device asked for until the reply (the button spins) and a refusal's line
  (`stale`, `power`, `blocked`, `busy`...) for that device, which shows on its row in the danger
  tone, as a failed job's `error.msg` does. The job is the row's while `store.job` is kind
  `firmware` with the row's id in `apps`; its stage words are `Format.storeStage`'s, and the ring
  fills from `fraction` (core's, which counts the bytes while it downloads). The backend
  words every failure by how far it got, so the row adds nothing to it.
- A skipped release wears the "Skipped" pill instead of its button and has Install VERSION
  Anyway in its menu (right click), sending `anyway: true` at once: the menu is the second
  step, and there is no plan for a dialog to show. From the ask until its job ends the row
  shows the button (spinning, then the ring and Cancel) in place of the pill. `unavailable` blocks the button (its
  tooltip) and is a line on the row as well. `maker_note` is one line after the rows; it alone
  shows the Updates part.
- A done firmware job keeps `store.job` (its `outcome.restart` is true whenever
  `restart_when` is set, so the flow doesn't dismiss it) and `FirmwareNews` says "Restart to
  finish the NAME update." with Restart Now (`RestartAsk`), or the shutdown line with no button:
  the row itself is read again after the job and may be gone. A job with nothing to say is
  dismissed by the flow and the row's leaving is the result.
- `last_result` stays in the summary for as long as it is fwupd's newest boot-time result, so
  it is shown once: `StoreSeen` (a QtCore `Settings` in the state folder) keeps the last `at`
  the Installed page showed (not one that only arrived while another page was up), and StoreApp
  holds the result for the rest of the window's life. The first window ever only remembers the
  newest result, so an old one from before Mars counted them never shows. A failed one offers
  Try again when the row for its `device` can still be installed; any run asked for that device
  (Try again, Update, Install Anyway) hides it.
- The summary under the title: core's whenever packages or firmware wait or something is
  skipped (core counts waiting firmware into its updates, size and restart); else "Everything is
  up to date", unless fwupd never downloaded its list (`checked` null), when it says firmware
  updates haven't been checked yet. The sidebar's Installed count adds `firmware.count` too.

## Plans and jobs

- The flow and its sheets (`PlanFlow`, `PlanSheet`, `AurSheet`, `PackageFold`, `PlanPackage`,
  `NewsNote`) live in design/parts/store: Settings > Drivers and the Welcome's apps page run the
  same copy.
- Every install, remove and Update all goes through `PlanFlow.ask` (StoreApp's `planAsked`):
  `store.plan`, then the plan sheet when there is something to read or decide (Update all and
  repair always; an install or remove only with `system_first`, any Arch news, or too little
  space), then the first-AUR sheet when `first_aur` lists packages, then `store.run {plan: id}`.
  A plain repo install runs at once. The password prompt comes from polkit after `store.run`.
- Update all's sheet lists the plan's `aur_updates` under "From the AUR" (`AurUpdates`), "Checking the
  AUR…" while the plan is `aur_checking` (`store.check_aur` then answers with them). The choice is
  the sheet's (`chosenAur`) and starts from each update's `selected` (core leaves the marked ones
  out). Selecting an update selects the ones it `needs`; taking one out takes out those that need
  it. A new package it brings is named under it, and its scripts are in "What changed".
- The sheet's sizes, count and restart line are those of the plan that will run: each change of the
  choice asks `store.choose_aur` for a new plan (`AurRevision`: after a short rest, stale replies
  dropped), and the old words stay until it answers. The update lines are made once per offer, not
  per plan, so an open "What changed" stays open. Continue waits for the newest answer, under the
  spinner; a refusal, or too little space, is a line in the sheet and the choice can be changed.
  Then the first-AUR sheet follows as for an install when the choice brings packages never
  installed before. With no update from the repos and nothing chosen, Continue is off.
- An update's diff is text from strangers: always plain text, with what core left off said
  ("and 120 more lines"). Every diff names the commit that gets built.
- Both sheets are `WindowDialog`s, not the screen-wide `Sheet`: the Store is an app window, and
  every dialog inside an app window is a `WindowDialog` (same Presence enter and leave). The
  sheet stays open, spinning, until `store.run` answers, so a refusal (`busy`, ...) lands in it.
- Each ask bumps a counter; a reply to an older ask, or one after the sheet was dismissed, is
  dropped.
- The Store passes the VAUR choice on install asks from every page, including Install Anyway.
  Update all keeps that choice through each selection. Only a plan can claim a build file
  match. The script sheet refuses to show a different commit if the AUR clone changed.
- Settings > Drivers uses the same flow through `askWith` (another verb that answers a plan,
  `drivers.plan`), with `follows` holding `store.job` while the page needs it and `dropped` when a
  sheet is dismissed (settings/devices/CONTEXT.md).
- A caller outside the Store names the `store.plan {kind: packages}` titles it asks for in
  `jobTitles`: a `store.job` with one of them and no `apps` is its job (`jobIsOurs`,
  `ourJobRuns`), whenever it started, so a page made mid-job still shows it. A job that names
  `apps` (an install) is its job when one of them is in `jobApps`. The job its own
  `store.run` started (the reply's `job` id, `startedJob`) stays its job until the next ask even
  when its title leaves `jobTitles` (a driver's device unplugged mid-job), so its end is still
  handled and dismissed. Such a flow
  dismisses only its own jobs, never the Store's, the Welcome's or Game's (an ended job left
  there is replaced by the next `store.run` anyway). Its end is handled once per job id:
  `ourJobEnded(job, problem, notice)`, `problem` being the error (not for a cancel) or, for a
  done job whose pacman hooks failed, `changedWords` (the caller's lead-in: a job's `kind` says
  install or remove, not what changed for the person) and which hooks; `notice` being what a
  done job still has to say (a restart, `.pacnew` files), since the dismiss takes the Store's
  own telling of it away. Then the job is dismissed, `store.job` staying followed until the
  dismiss answers. A plan carries no caller tag: the title is already required and shown, and
  a tag would run through the planner, the job and their tests for the same answer. Settings >
  Drivers and the Dictation window's GPU support use it. A caller with no title to be found by
  (the Bluetooth panel's Get, which asks by `pkg:` id) sets `ownsEveryJob: false` instead: its
  job is only the one its own `store.run` started, told and dismissed the same way, so a page
  made mid-job doesn't find it again.
- In the Welcome the sheets are `WindowDialog`s too: they land in the Welcome's own full-screen
  layer, over its card.
- `outcome.not_built` (AUR updates whose build failed while the rest went on) keeps the done job, and
  Installed says which stayed at their version, until the next ask.
- `store.dismiss`: a done job with nothing to read (no restart, hook errors, new settings
  files or failed builds) and a canceled one go as soon as the window is active; a failed job, or
  a done one with something to say, stays until the next ask, so its words stay where they were shown.

## Keys

- The page has the keyboard from the first frame. A letter it doesn't take goes to the search
  field (`ListKeys.typedLetter`), so typing searches without a click.
- Down in the search field hands focus to the page: a page puts its cursor on its first row when
  it gets focus from there; Enter opens what the cursor is on. `SearchPage` only ever gets focus
  that way, so it does this on focus. `CategoryPage` also gets focus from sidebar clicks, which
  must not ring a row: it starts its cursor on the first arrow key (`moveCursor(0)` for a caller
  that knows the focus came from the field; `InstalledPage` works the same way). Arrows in search
  move the cursor only; Enter or a click picks into the pane. Category: Left/Right step, Up/Down
  move a line.
- Escape: clears a search (back to the place it covered), else leaves the empty search field for
  the page, else does nothing. The app page (Expand) steps back before any of these.

## Topic shapes the code relies on

- `store.categories` items carry `glyph` as the glyph's own character (as `power` and `vpn`
  send them), shown as is.
- `store.online` false (not missing) shows the offline line, so a backend still starting never
  flashes it.
