# qml/store: the Store window

`StoreApp` is the root of `mars-ui --app store` (app id `com.marslinux.store`, lock `store.pid`),
started, raised (`store.raise`) and closed (`store.close`, on `store.events`) by core's `store`
module, as Settings is. Words: `src/mars-shell/GLOSSARY.md`, "Store". Topics and commands:
`core/INTERFACE.md`, `store`.

## Pages

- One `Loader` shows one page: `SearchPage { query }` while the search field holds text, else the
  sidebar's place: `TodayPage`, `InstalledPage`, `CategoryPage { category }` (an item of
  `store.categories`). Moving between two categories keeps the same `CategoryPage` and changes
  its `category`: the page resets its own scroll and chips when that changes. Typing keeps the
  same `SearchPage`; it sends `store.query` itself. `recent` (Today's "See all") shows
  `RecentPage`; Escape there goes back to Today.
- An app opens in `AppPage`, one page for every kind of app (rich or bare, repo or AUR,
  installed or not decide which parts show), inside the one `Expand` over the page area (the
  offline line stays above it). A row's `aimed` prepares it (StoreApp keeps the id and the
  row's icon and name so the header shows them at once and Expand can measure them before the
  app's data arrives), `picked` opens it; Enter gives
  only `picked`, which prepares and opens together. The page asks for screenshots only once
  Expand rests. Typing, the sidebar and Ctrl+1 / Ctrl+2 change the view behind, so the page
  leaves (`Expand.leave`: fades over the new view) instead of flying into a card; picking the
  place already shown, with no search, is going back to it and flies home (`stepBack`).
- Two columns while the page is at least `storeTwoColumnsFrom` wide and has a main column
  (screenshots, description or release notes); else one column, and a bare page's
  Information sits right under the header. Installed apps show release notes above the
  screenshots.
- A page is a `FocusScope` and owns its padding (`Tokens.storePageTop`, `storePageX`,
  `storePageBottom`; the app page `storeAppX`, `storeAppTop`, or `storePaneTop` in the search
  pane). The `store*` spacing tokens are the settled mock's numbers. The offline line sits in that padding and pushes the page down while shown.
- Sidebar switches, Ctrl+1 / Ctrl+2 and typing are instant by decision: no motion.
- Category rows sit in pairs (`RowPair`, one ListView delegate per line of two) rather than a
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
  update brought, word "Skipped" in GLOSSARY.md), then every installed app by name (version ·
  size), with a heading over each part only while updates wait or something is skipped. A
  skipped row says "UNDONE came in an update that was undone · INSTALLED installed" (core's
  versions without epoch or pkgrel; it never blames the package) and wears a
  "Skipped" `StatusPill` instead of its button (`AppRow.pill`); it is an ordinary row for the
  keyboard cursor and still opens the app. The other waiting packages
  (`store.installed.system`, skipped system packages last, with `held: true`) are one folded
  line under the Updates part: "2 system packages · 1 skipped", or "1 system package skipped"
  when only skipped ones are left (in the delegate that starts "All apps", so the page keeps one
  list). The summary is core's (`installed.summary`) whenever anything waits or is skipped, so
  it never says up to date with a package skipped; Update all and the badge count only real
  updates. The fold is `PackageFold`, the plan sheet's package list too: its lines are a
  `ScrollList`, so a long list makes only the lines in view. Update all becomes the job's
  progress bar while an `update_all` job runs.
- A row's menu (right click, Menu key) holds "Install OFFERED Anyway…" for a skipped row (the
  version pacman would install, which may be below the undone one) and Remove for rows with
  `removable` true, skipped or not. Remove asks again with `Menu.confirm`. Install Anyway asks
  only once the plan is back (`PlanFlow`, its `ConfirmDialog`), because only the plan knows the
  other skipped packages it needs ("It also installs icu 78.1, skipped too."); `Menu.confirm`
  can't hold it either: its heading is one unwrapped line and its one choice is red, and this
  puts a version back rather than destroying anything, so the dialog's button is the primary
  one. Both go out as `StoreApp.planAsked(kind, id)`: `remove`, `install_anyway`.
- The window opens on the page `store.page {page, opens}` names (`today` or `installed`) and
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
  back to what had it. Ctrl+1 / Ctrl+2 close it with the page behind.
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
- `store.results` is one state for every query: the page takes an answer only when its `gen`
  and `text` are the last it sent, so a page never shows an older page's results or a stale
  query's; until then the previous answer stays drawn.
  The result list's model is the entry count, not the arrays: a ListView given a new array
  rebuilds every row and jumps to the top, and the same answer comes again each time icons land.
  Only a new `gen` puts the cursor and the list back at the top.

## Plans and jobs

- The flow and its sheets (`PlanFlow`, `PlanSheet`, `AurSheet`, `PackageFold`, `PlanPackage`,
  `NewsNote`) live in design/parts/store: Settings > Drivers and the Welcome's apps page run the
  same copy.
- Every install, remove and Update all goes through `PlanFlow.ask` (StoreApp's `planAsked`):
  `store.plan`, then the plan sheet when there is something to read or decide (Update all and
  repair always; an install or remove only with `system_first`, any Arch news, or too little
  space), then the first-AUR sheet when `first_aur` lists packages, then `store.run {plan: id}`.
  A plain repo install runs at once. The password prompt comes from polkit after `store.run`.
- Both sheets are `WindowDialog`s, not the screen-wide `Sheet`: the Store is an app window, and
  every dialog inside an app window is a `WindowDialog` (same Presence enter and leave). The
  sheet stays open, spinning, until `store.run` answers, so a refusal (`busy`, ...) lands in it.
- Each ask bumps a counter; a reply to an older ask, or one after the sheet was dismissed, is
  dropped.
- Settings > Drivers uses the same flow through `askWith` (another verb that answers a plan,
  `drivers.plan`), with `follows` holding `store.job` while the page needs it and `dropped` when a
  sheet is dismissed (settings/devices/CONTEXT.md).
- A caller outside the Store names the `store.plan {kind: packages}` titles it asks for in
  `jobTitles`: a `store.job` with one of them and no `apps` is its job (`jobIsOurs`,
  `ourJobRuns`), whenever it started, so a page made mid-job still shows it. Such a flow
  dismisses only its own jobs, never the Store's, the Welcome's or Game's (an ended job left
  there is replaced by the next `store.run` anyway). Its end is handled once per job id:
  `ourJobEnded(job, problem, notice)`, `problem` being the error (not for a cancel) or, for a
  done job whose pacman hooks failed, `changedWords` (the caller's lead-in: a job's `kind` says
  install or remove, not what changed for the person) and which hooks; `notice` being what a
  done job still has to say (a restart, `.pacnew` files), since the dismiss takes the Store's
  own telling of it away. Then the job is dismissed, `store.job` staying followed until the
  dismiss answers. A plan carries no caller tag: the title is already required and shown, and
  a tag would run through the planner, the job and their tests for the same answer. Settings >
  Drivers and the Dictation window's GPU support use it.
- In the Welcome the sheets are `WindowDialog`s too: they land in the Welcome's own full-screen
  layer, over its card.
- `store.dismiss`: a done job with nothing to read (no restart, hook errors or new settings
  files) and a canceled one go as soon as the window is active; a failed job, or a done one
  with something to say, stays until the next ask, so its words stay where they were shown.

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
